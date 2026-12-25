//! The renderer's tests, the corpus's shape, and the differential run that is the point of both.
//!
//! Two decision procedures read one frozen table and their answers are compared. The Rust side is
//! `corpus::rust_verdict`, which explores the table directly; the other side is a TLA+ module rendered by
//! [`specfence::render`] and run by a model checker. A verdict they disagree on is either a renderer that
//! lost a row or a reading of the table that drifted, and both are worth failing for.
//!
//! The corpus lives under `spec/model/corpus/`: one table per chart in `tables/`, and `corpus.json`
//! recording the verdict each side must reach plus one digest over every rendered byte. The digest is
//! pinned so that changing the rendering is a deliberate change to the record rather than a silent one.
//!
//! The model checker is a development tool, not a dependency of this crate: it is found on disk and run
//! through `node`, and when it is not there the tests that need it report `not run` on stderr instead of
//! passing quietly. `SPECFENCE_CORPUS=require` turns that report into a failure, which is the switch a job
//! that owns the tool should set.

mod corpus;

use corpus::{chart_named, clean, corpus_digest, has_a_cycle_of_non_terminals, has_a_dead_end};
use corpus::{manifest, render_corpus, render_of, scratch_dir, set_of, table_of, Chart, Verdict};
use corpus::{CHILD_ENV, CHILD_MARKER};
use specfence::render::{self, Rendered};
use specfence::spec::{self, Taint};
use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

const NO_ROWS: &str = include_str!("fixtures/no_rows.json");
const QUOTE_IN_ID: &str = include_str!("fixtures/quote_in_id.json");

#[test]
fn module_names_are_fixed_by_the_chart_name() {
    assert_eq!(render::module_name("safe").expect("a name"), "Safe");
    assert_eq!(render::module_name("source_entry").expect("it"), "SourceEntry");
    assert_eq!(render::module_name("no_terminal").expect("it"), "NoTerminal");
    for refused in [
        "", "Safe", "9lives", "two__words", "trailing_", "_leading", "with-dash", "with.dot", "next",
        "init", "spec", "stay",
    ] {
        assert!(
            render::module_name(refused).is_err(),
            "{refused:?} must not become a module name"
        );
    }
}

#[test]
fn the_manifest_and_the_table_directory_name_the_same_charts() {
    let manifest = manifest();
    assert_eq!(manifest.schema, 1, "the corpus is at a known schema");
    let listed: BTreeSet<String> = manifest.charts.iter().map(|row| row.table.clone()).collect();
    let on_disk = table_files();
    assert_eq!(
        listed, on_disk,
        "a chart on disk and not in the manifest is a chart nobody checks"
    );
    let names: BTreeSet<&str> = manifest.charts.iter().map(|row| row.chart.as_str()).collect();
    assert_eq!(names.len(), manifest.charts.len(), "chart names are unique");
    assert!(
        manifest.charts.len() >= 8,
        "the corpus is {} charts, and a differential run over a handful is not a corpus",
        manifest.charts.len()
    );
}

fn table_files() -> BTreeSet<String> {
    let directory = corpus::corpus().join("tables");
    fs::read_dir(directory)
        .expect("the table directory is readable")
        .map(|entry| entry.expect("a directory entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect()
}

#[test]
fn the_rust_side_reaches_the_verdict_the_manifest_records() {
    for chart in &manifest().charts {
        let reached = corpus::rust_verdict(&table_of(chart));
        assert_eq!(
            reached,
            chart.rust,
            "chart {}: the Rust side reaches {reached} and the manifest records {}",
            chart.describe(),
            chart.rust
        );
        assert_eq!(
            chart.model, chart.rust,
            "chart {}: the manifest records a disagreement ({:?} against {}) where it must record one verdict twice",
            chart.describe(),
            chart.model,
            chart.rust
        );
    }
}

#[test]
fn a_chart_reaches_one_fault_so_the_verdict_cannot_depend_on_search_order() {
    for chart in &manifest().charts {
        assert_one_fault(chart);
    }
}

fn assert_one_fault(chart: &Chart) {
    let table = table_of(chart);
    let dead_end = has_a_dead_end(&table);
    let violated = corpus::rust_verdict(&table) == Verdict::Violated;
    assert!(
        !(violated && dead_end),
        "chart {} reaches a tainted sink and a dead end, so the checker's first error depends on its search order",
        chart.describe()
    );
    assert!(
        !(dead_end && has_a_cycle_of_non_terminals(&table)),
        "chart {} reaches a dead end and a cycle, so a deadlock and a liveness failure compete",
        chart.describe()
    );
}

#[test]
fn the_configuration_asks_the_three_questions_the_issue_names() {
    let rendered = render_of(&chart_named("safe"));
    assert_eq!(
        rendered.config(),
        "SPECIFICATION Spec\nINVARIANT NoExfilAfterUntrustedRead\nPROPERTY TerminalReachable\nCHECK_DEADLOCK TRUE\n"
    );
    assert!(rendered.source().contains(&format!(
        "\n{0} ==\n  (node \\in {{\"outbox\"}}) => (~tainted \\/ approved)\n",
        render::INVARIANT
    )));
    assert!(rendered.source().contains(&format!(
        "\n{0} ==\n  <>[](node \\in {{\"done\"}})\n",
        render::PROPERTY
    )));
}

#[test]
fn the_module_names_the_table_bytes_it_was_rendered_from() {
    for chart in &manifest().charts {
        let table = table_of(chart);
        let rendered = render_of(chart);
        let banner = first_line(&rendered);
        assert!(
            banner.ends_with(&spec::table_hash(&table)),
            "chart {}: the banner does not carry the table hash",
            chart.describe()
        );
        assert!(
            rendered.source().contains(&module_header(rendered.module())),
            "chart {}: the module is not named in its own header",
            chart.describe()
        );
        assert_eq!(rendered.module_file(), format!("{}.tla", rendered.module()));
        assert_eq!(rendered.config_file(), format!("{}.cfg", rendered.module()));
    }
}

fn first_line(rendered: &Rendered) -> &str {
    rendered.source().lines().next().unwrap_or_default()
}

fn module_header(module: &str) -> String {
    format!("\n---- MODULE {module} ----\n")
}

#[test]
fn every_row_becomes_one_action_and_every_set_lists_its_members() {
    for chart in &manifest().charts {
        assert_every_row_is_an_action(chart);
    }
}

fn assert_every_row_is_an_action(chart: &Chart) {
    let table = table_of(chart);
    let rendered = render_of(chart);
    let actions = rendered.source().matches("\nAction_").count();
    assert_eq!(
        actions,
        table.transitions().len(),
        "chart {}: {actions} actions for {} rows",
        chart.describe(),
        table.transitions().len()
    );
    for row in table.transitions() {
        assert_row(chart, &rendered, row);
    }
    assert_sets(chart, &table, &rendered);
}

fn assert_row(chart: &Chart, rendered: &Rendered, row: &spec::Transition) {
    assert!(
        rendered
            .source()
            .contains(&step(row.from_state(), row.to_state())),
        "chart {}: no action for {} -> {}",
        chart.describe(),
        row.from_state(),
        row.to_state()
    );
}

fn step(from: &str, to: &str) -> String {
    format!("  /\\ node = \"{from}\"\n  /\\ node' = \"{to}\"\n")
}

fn assert_sets(chart: &Chart, table: &spec::ValidatedTable, rendered: &Rendered) {
    let terminals = set_of(table, |state| state.terminal());
    assert!(
        rendered
            .source()
            .contains(&format!("<>[](node \\in {terminals})")),
        "chart {}: the terminal set is not the table's",
        chart.describe()
    );
    let sinks = set_of(table, |state| state.taint() == Taint::Sink);
    assert!(
        rendered
            .source()
            .contains(&format!("(node \\in {sinks}) => (~tainted \\/ approved)")),
        "chart {}: the sink set is not the table's",
        chart.describe()
    );
}

#[test]
fn taint_is_set_by_the_node_that_is_entered_and_by_the_entry() {
    let source_entry = chart_named("source_entry");
    let rendered = render_of(&source_entry);
    assert!(rendered.source().contains(
        "\nInit ==\n  /\\ node = \"read\"\n  /\\ tainted = TRUE\n  /\\ approved = FALSE\n"
    ));
    assert_eq!(
        corpus::rust_verdict(&table_of(&source_entry)),
        Verdict::Violated
    );

    let safe = render_of(&chart_named("safe"));
    assert!(safe.source().contains(
        "  /\\ node' = \"approval\"\n  /\\ UNCHANGED tainted\n  /\\ approved' = TRUE\n"
    ));
}

#[test]
fn a_table_with_no_rows_and_no_terminal_renders_a_next_that_never_happens() {
    let table = spec::parse(NO_ROWS).expect("the no-rows fixture parses");
    let rendered = render::render(&table, "no_rows").expect("renders");
    assert!(rendered.source().contains("\nNext ==\n  FALSE\n"));
    assert!(rendered.source().contains("\n  <>[](node \\in {})\n"));
    assert!(rendered
        .source()
        .contains("\n  (node \\in {}) => (~tainted \\/ approved)\n"));
    assert!(
        !rendered.source().contains("Stay"),
        "a table with no terminal state has nothing to stutter in"
    );
    assert_eq!(corpus::rust_verdict(&table), Verdict::Deadlocked);
}

#[test]
fn a_quote_in_an_identifier_is_refused_before_it_can_reach_a_tla_literal() {
    let error = spec::parse(QUOTE_IN_ID).expect_err("a quote is not an identifier");
    assert!(
        matches!(error, spec::SpecError::InvalidName { .. }),
        "the refusal is about the name, not about the schema: {error:?}"
    );
}

#[test]
fn rendering_the_corpus_twice_is_byte_identical() {
    let manifest = manifest();
    assert_eq!(
        render_corpus(&manifest.charts),
        render_corpus(&manifest.charts)
    );
}

#[test]
fn rendering_the_corpus_is_byte_identical_in_another_process() {
    let manifest = manifest();
    let digest = corpus_digest(&render_corpus(&manifest.charts));
    if std::env::var_os(CHILD_ENV).is_some() {
        println!("{CHILD_MARKER}{digest}");
        return;
    }
    let in_child = child_digest();
    assert_eq!(
        in_child.as_deref(),
        Some(digest.as_str()),
        "the second process rendered different bytes"
    );
}

fn child_digest() -> Option<String> {
    let binary = std::env::current_exe().expect("the test binary has a path");
    let output = Command::new(binary)
        .args([
            "--exact",
            "rendering_the_corpus_is_byte_identical_in_another_process",
            "--nocapture",
        ])
        .env(CHILD_ENV, "1")
        .output()
        .expect("the test binary can start a copy of itself");
    assert!(
        output.status.success(),
        "the second process failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .find_map(|text| text.trim().strip_prefix(CHILD_MARKER));
    line.map(str::to_string)
}

#[test]
fn the_rendered_corpus_matches_the_digest_the_manifest_pins() {
    let manifest = manifest();
    let reached = corpus_digest(&render_corpus(&manifest.charts));
    assert_eq!(
        reached, manifest.render_digest,
        "the rendering changed: if that is deliberate, record `{reached}` in the corpus manifest"
    );
}

#[test]
fn the_crate_carries_no_dependency_on_the_checker_and_starts_no_process() {
    let cargo = fs::read_to_string(corpus::root().join("Cargo.toml")).expect("Cargo.toml is readable");
    for needle in ["everystate", "[dev-dependencies]"] {
        assert!(
            !cargo.contains(needle),
            "Cargo.toml carries {needle:?}: the checker is a development tool, never a dependency"
        );
    }
    for path in source_files() {
        let source = fs::read_to_string(&path).expect("a source file is readable");
        assert_no_reach(&path, &source);
    }
}

fn source_files() -> Vec<std::path::PathBuf> {
    let directory = corpus::root().join("src");
    fs::read_dir(directory)
        .expect("src is readable")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().and_then(std::ffi::OsStr::to_str) == Some("rs"))
        .collect()
}

fn assert_no_reach(path: &std::path::Path, source: &str) {
    for needle in ["everystate", "std::process", "Command::new"] {
        assert!(
            !source.contains(needle),
            "{} carries {needle:?}, so a production path reaches the checker",
            path.display()
        );
    }
}

#[test]
fn the_safe_chart_reports_no_error_and_the_unsafe_chart_reports_the_invariant() {
    let Some(checker) = corpus::checker_or_report() else {
        return;
    };
    let dir = scratch_dir("safe-and-unsafe");
    for (name, expected) in [("safe", Verdict::Holds), ("unsafe", Verdict::Violated)] {
        let rendered = render_of(&chart_named(name));
        let reached = corpus::check(&checker, &rendered, &dir)
            .unwrap_or_else(|error| panic!("chart {name}: {error}"));
        assert_eq!(reached, expected, "chart {name}");
    }
    clean(&dir);
}

#[test]
fn the_checker_agrees_with_the_rust_side_on_every_chart() {
    let Some(checker) = corpus::checker_or_report() else {
        return;
    };
    let manifest = manifest();
    let dir = scratch_dir("every-chart");
    for chart in &manifest.charts {
        let table = table_of(chart);
        let rendered = render_of(chart);
        let model = corpus::check(&checker, &rendered, &dir)
            .unwrap_or_else(|error| panic!("chart {}: {error}", chart.describe()));
        assert_eq!(
            model,
            corpus::rust_verdict(&table),
            "chart {}: the checker reaches {model} and the Rust side reaches {}",
            chart.describe(),
            corpus::rust_verdict(&table)
        );
        assert_eq!(
            model,
            chart.model,
            "chart {}: the checker reaches {model} and the manifest records {}",
            chart.describe(),
            chart.model
        );
    }
    clean(&dir);
}
