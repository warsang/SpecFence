pub mod support;

use specfence::catalog::{
    label, ArtifactDigest, LabelledTool, PackEntry, Packs, Provenance, ToolLabels,
};
use specfence::lock::{verify, DocumentError, Lock, LockEntry, LockError};
#[cfg(feature = "pin-emit")]
use specfence::pin_emit::{emit, write};
use std::path::{Path, PathBuf};
use support::{
    descriptor, digest_of, entry, filesystem_pack, pack, packs, packs_of, ARTIFACT_FS,
    ARTIFACT_NOTES, PACK_ID, PACK_VERSION, TOOL_NOTES, TOOL_READ, TOOL_WRITE,
};

const PIN: &str = include_str!("fixtures/catalog.lock");
const WRITE_CALLS: [&str; 8] = [
    "std::fs::write",
    "File::create",
    "OpenOptions",
    "write_all",
    "fs::remove",
    "fs::rename",
    "fs::copy",
    "set_permissions",
];
const SHORT_DIGEST: &str = "sha256:cccc";
const CLEARED: ToolLabels = ToolLabels {
    reads_untrusted: false,
    carries_data_out: false,
};

fn labels(carries_data_out: bool) -> ToolLabels {
    ToolLabels {
        reads_untrusted: false,
        carries_data_out,
    }
}

/// The version of the pack a curated label came from, so a drift assertion is one line.
fn pack_version(provenance: &Provenance) -> &str {
    match provenance {
        Provenance::Curated { version, .. } => version,
        Provenance::Assumed => panic!("an assumed label names no pack"),
    }
}

fn notes_pack() -> Provenance {
    Provenance::Curated {
        pack: "notes".to_string(),
        version: "1.0.0".to_string(),
    }
}

#[cfg(feature = "pin-emit")]
fn curated() -> Provenance {
    Provenance::Curated {
        pack: PACK_ID.to_string(),
        version: PACK_VERSION.to_string(),
    }
}

fn staged(name: &str, contents: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, contents).expect("the test can stage a document");
    path
}

fn pinned(name: &str) -> Lock {
    Lock::load(staged(name, PIN)).expect("the fixture pin loads")
}

fn observed(packs: &Packs) -> Vec<LabelledTool> {
    [
        descriptor(ARTIFACT_FS, TOOL_READ),
        descriptor(ARTIFACT_FS, TOOL_WRITE),
        descriptor(ARTIFACT_NOTES, TOOL_NOTES),
    ]
    .iter()
    .map(|descriptor| label(descriptor, packs))
    .collect()
}

fn curated_entry(tool: &str, labels: ToolLabels, version: &str) -> String {
    entry_document(
        digest_of(ARTIFACT_FS),
        tool,
        labels,
        Provenance::Curated {
            pack: PACK_ID.to_string(),
            version: version.to_string(),
        },
    )
}

fn assumed_entry(tool: &str) -> String {
    entry_document(
        digest_of(ARTIFACT_NOTES),
        tool,
        ToolLabels::RESTRICTIVE,
        Provenance::Assumed,
    )
}

/// A pin entry as the loader reads it, produced by the same type rather than by hand, so the document
/// shape cannot drift from the struct that parses it.
fn entry_document(
    artifact_digest: ArtifactDigest,
    tool: &str,
    labels: ToolLabels,
    provenance: Provenance,
) -> String {
    let entry = LockEntry {
        artifact_digest,
        tool: tool.to_string(),
        labels,
        provenance,
    };
    serde_json::to_string(&entry).expect("a pin entry is a JSON object")
}

fn document(entries: &[String]) -> String {
    format!(r#"{{"version":1,"entries":[{}]}}"#, entries.join(","))
}

fn packs_with_a_cleared_carries_data_out_bit() -> Packs {
    let weakened = pack(
        PACK_ID,
        PACK_VERSION,
        vec![
            entry(ARTIFACT_FS, TOOL_READ, false, false),
            entry(ARTIFACT_FS, TOOL_WRITE, false, false),
        ],
    );
    packs_of(&[weakened])
}

fn packs_claiming_notes() -> Packs {
    let notes = pack(
        "notes",
        "1.0.0",
        vec![PackEntry {
            artifact_digest: digest_of(ARTIFACT_NOTES),
            tool: TOOL_NOTES.to_string(),
            labels: ToolLabels::RESTRICTIVE,
        }],
    );
    packs_of(&[filesystem_pack(), notes])
}

fn bumped_pack(version: &str) -> Packs {
    let bumped = pack(
        PACK_ID,
        version,
        vec![
            entry(ARTIFACT_FS, TOOL_READ, false, false),
            entry(ARTIFACT_FS, TOOL_WRITE, false, true),
        ],
    );
    packs_of(&[bumped])
}

#[test]
fn a_matching_observation_verifies() {
    assert_eq!(
        verify(&pinned("matching.pin"), &observed(&packs())),
        Ok(()),
        "the fixture pin was written from the same packs the runtime labels with"
    );
}

#[test]
fn a_tool_that_appeared_after_locking_is_denied() {
    let mut tools = observed(&packs());
    tools.push(label(&descriptor(ARTIFACT_NOTES, "notes.send"), &packs()));
    match verify(&pinned("appeared.pin"), &tools) {
        Err(error) => {
            assert_eq!(error.tool(), "notes.send");
            assert!(matches!(error, LockError::ToolAppeared { .. }));
        }
        Ok(()) => panic!("a new tool must deny"),
    }
}

#[test]
fn a_tool_whose_artifact_changed_is_denied() {
    let tools = [
        descriptor(ARTIFACT_FS, TOOL_READ),
        descriptor(ARTIFACT_FS, TOOL_WRITE),
        descriptor(ARTIFACT_FS, TOOL_NOTES),
    ]
    .iter()
    .map(|descriptor| label(descriptor, &packs()))
    .collect::<Vec<_>>();
    match verify(&pinned("artifact.pin"), &tools) {
        Err(LockError::DigestChanged {
            tool,
            pinned: pinned_digest,
            observed: observed_digest,
        }) => {
            assert_eq!(tool, TOOL_NOTES);
            assert_eq!(pinned_digest.as_hex(), digest_of(ARTIFACT_NOTES).as_hex());
            assert_eq!(observed_digest.as_hex(), digest_of(ARTIFACT_FS).as_hex());
        }
        other => panic!("a changed artifact must deny, got {other:?}"),
    }
}

#[test]
fn a_locked_tool_that_vanished_is_denied() {
    let tools = [
        descriptor(ARTIFACT_FS, TOOL_READ),
        descriptor(ARTIFACT_FS, TOOL_WRITE),
    ]
    .iter()
    .map(|descriptor| label(descriptor, &packs()))
    .collect::<Vec<_>>();
    match verify(&pinned("vanished.pin"), &tools) {
        Err(LockError::MissingTool { tool }) => assert_eq!(tool, TOOL_NOTES),
        other => panic!("a removed tool must deny, got {other:?}"),
    }
}

#[test]
fn a_relabelled_tool_with_an_unchanged_digest_is_denied() {
    let cleared = verify(
        &pinned("relabelled.pin"),
        &observed(&packs_with_a_cleared_carries_data_out_bit()),
    );
    match cleared {
        Err(LockError::LabelChanged {
            tool,
            pinned: pinned_labels,
            observed: observed_labels,
        }) => {
            assert_eq!(tool, TOOL_WRITE);
            assert!(
                pinned_labels.carries_data_out,
                "the reviewed pin said fs.write carries data out"
            );
            assert!(
                !observed_labels.carries_data_out,
                "the runtime is about to gate on a weaker label than the one reviewed"
            );
        }
        other => panic!("clearing a bit under an unchanged digest must deny, got {other:?}"),
    }

    let tightened = document(&[
        curated_entry(TOOL_READ, CLEARED, PACK_VERSION),
        curated_entry(TOOL_WRITE, CLEARED, PACK_VERSION),
        assumed_entry(TOOL_NOTES),
    ]);
    let weaker_pin = Lock::load(staged("weaker.pin", &tightened)).expect("the document loads");
    match verify(&weaker_pin, &observed(&packs())) {
        Err(LockError::LabelChanged {
            tool,
            pinned: pinned_labels,
            observed: observed_labels,
        }) => {
            assert_eq!(tool, TOOL_WRITE);
            assert!(!pinned_labels.carries_data_out);
            assert!(observed_labels.carries_data_out);
        }
        other => panic!("drift in either direction must deny, got {other:?}"),
    }
}

#[test]
fn a_provenance_change_with_an_unchanged_digest_is_denied() {
    match verify(
        &pinned("provenance.pin"),
        &observed(&packs_claiming_notes()),
    ) {
        Err(LockError::ProvenanceChanged {
            tool,
            pinned: pinned_as,
            observed: observed_as,
        }) => {
            assert_eq!(tool, TOOL_NOTES);
            assert_eq!(pinned_as, Provenance::Assumed);
            assert_eq!(observed_as, notes_pack());
        }
        other => panic!("a label that changed tier under the same digest must deny, got {other:?}"),
    }
}

#[test]
fn a_pack_version_bump_is_denied() {
    match verify(&pinned("bumped.pin"), &observed(&bumped_pack("1.0.1"))) {
        Err(LockError::PackChanged {
            tool,
            pinned: pinned_pack,
            observed: observed_pack,
        }) => {
            assert_eq!(tool, TOOL_READ);
            assert_eq!(pack_version(&pinned_pack), PACK_VERSION);
            assert_eq!(pack_version(&observed_pack), "1.0.1");
        }
        other => panic!("a pack bump must be visible as a deny, got {other:?}"),
    }
}

#[test]
fn an_absent_catalog_denies_rather_than_verifies() {
    match verify(&pinned("absent-catalog.pin"), &observed(&Packs::default())) {
        Err(LockError::LabelChanged { tool, .. }) => assert_eq!(tool, TOOL_READ),
        other => panic!(
            "with no pack the runtime labels every tool restrictively and must deny, got {other:?}"
        ),
    }
}

#[test]
fn an_ambivalent_observation_is_denied() {
    let mut tools = observed(&packs());
    tools.push(LabelledTool {
        descriptor: descriptor(ARTIFACT_FS, TOOL_READ),
        labels: ToolLabels::RESTRICTIVE,
        provenance: Provenance::Assumed,
    });
    match verify(&pinned("ambivalent.pin"), &tools) {
        Err(LockError::AmbiguousObservation { tool }) => assert_eq!(tool, TOOL_READ),
        other => panic!("two answers for one tool must deny, got {other:?}"),
    }
}

#[test]
fn a_missing_pin_file_is_refused() {
    let absent = Path::new(env!("CARGO_TARGET_TMPDIR")).join("not-there.pin");
    match Lock::load(&absent) {
        Err(error) => {
            assert!(matches!(error, DocumentError::Missing { .. }));
            assert_eq!(error.code(), "CATALOG_PIN_MISSING");
        }
        Ok(_) => panic!("a missing pin must not load"),
    }
}

#[test]
fn an_empty_document_is_refused() {
    assert!(matches!(
        Lock::load(staged("empty.pin", "")),
        Err(DocumentError::Unparseable)
    ));
}

#[test]
fn a_pin_without_entries_is_refused() {
    let empty = r#"{"version": 1, "entries": []}"#;
    assert!(matches!(
        Lock::load(staged("no-entries.pin", empty)),
        Err(DocumentError::Empty)
    ));
}

#[test]
fn a_pin_version_this_code_does_not_know_is_refused() {
    let future = r#"{"version": 9, "entries": []}"#;
    assert!(matches!(
        Lock::load(staged("future.pin", future)),
        Err(DocumentError::UnsupportedVersion { found: 9 })
    ));
}

#[test]
fn a_pin_naming_a_tool_twice_is_refused() {
    let twice = document(&[
        curated_entry(TOOL_READ, CLEARED, PACK_VERSION),
        curated_entry(TOOL_READ, labels(true), PACK_VERSION),
    ]);
    match Lock::load(staged("twice.pin", &twice)) {
        Err(DocumentError::ContradictoryDuplicate { tool }) => assert_eq!(tool, TOOL_READ),
        other => panic!("a document with two answers for one tool must not load, got {other:?}"),
    }
}

#[test]
fn a_pin_with_a_malformed_digest_is_refused() {
    let valid = document(&[curated_entry(TOOL_READ, CLEARED, PACK_VERSION)]);
    let malformed = valid.replace(&digest_of(ARTIFACT_FS).to_string(), SHORT_DIGEST);
    assert!(matches!(
        Lock::load(staged("malformed.pin", &malformed)),
        Err(DocumentError::Unparseable)
    ));
}

#[test]
fn the_lock_hash_changes_when_a_label_changes() {
    let entries = |carries_data_out: bool| {
        [
            curated_entry(TOOL_READ, CLEARED, PACK_VERSION),
            curated_entry(TOOL_WRITE, labels(carries_data_out), PACK_VERSION),
        ]
    };
    let base = Lock::load(staged("hash-base.pin", &document(&entries(true))))
        .expect("the base pin loads");
    let altered = Lock::load(staged("hash-altered.pin", &document(&entries(false))))
        .expect("the altered pin loads");
    assert_ne!(
        base.hash().expect("the pin encodes"),
        altered.hash().expect("the pin encodes")
    );
}

#[test]
fn the_lock_hash_is_stable_across_a_serialisation_round_trip() {
    let base = Lock::load(staged("round-trip-source.pin", PIN)).expect("the fixture pin loads");
    let serialised = serde_json::to_string(&base).expect("the pin serialises");
    let reparsed =
        Lock::load(staged("round-trip-reparsed.pin", &serialised)).expect("the written pin loads");
    assert_eq!(
        base.hash().expect("the pin encodes"),
        reparsed.hash().expect("the pin encodes")
    );
    assert_eq!(base, reparsed);
}

#[test]
fn the_runtime_path_never_writes_the_pin_file() {
    let path = staged("runtime.pin", PIN);
    let before = std::fs::read(&path).expect("the staged pin is readable");
    let before_modified = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .expect("the staged pin carries a modification time");

    let lock = Lock::load(&path).expect("the staged pin loads");
    verify(&lock, &observed(&packs())).expect("the staged pin matches its observation");

    let after = std::fs::read(&path).expect("the pin is still readable");
    let after_modified = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .expect("the pin still carries a modification time");
    assert_eq!(
        before, after,
        "the runtime path rewrote the pin it was verifying"
    );
    assert_eq!(
        before_modified, after_modified,
        "the runtime path touched the pin file it was verifying"
    );
}

#[test]
fn no_module_the_runtime_builds_can_write_to_disk() {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut inspected = 0;
    for entry in std::fs::read_dir(&sources).expect("src is readable") {
        let path = entry.expect("a readable directory entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs")
            || name == "pin_emit.rs"
        {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a source file is readable");
        for forbidden in WRITE_CALLS {
            assert!(
                !source.contains(forbidden),
                "{name} reaches {forbidden}, so a build that verifies a pin can also mint or move one"
            );
        }
        inspected += 1;
    }
    assert!(
        inspected > 0,
        "the scan read no module, so it cannot report a pass"
    );
}

#[cfg(feature = "pin-emit")]
#[test]
fn lock_is_ordered_and_repeatable() {
    let first = emit(&observed(&packs())).expect("the observation pins");
    let mut reversed = observed(&packs());
    reversed.reverse();
    let second = emit(&reversed).expect("the reversed observation pins");
    assert_eq!(
        first, second,
        "lock order must not depend on discovery order"
    );
    assert_eq!(
        first.hash().expect("the pin encodes"),
        second.hash().expect("the pin encodes")
    );
}

#[cfg(feature = "pin-emit")]
#[test]
fn duplicate_descriptors_are_collapsed() {
    let mut tools = observed(&packs());
    tools.push(tools[0].clone());
    let doubled = emit(&tools).expect("identical duplicates fold");
    assert_eq!(doubled.entries().len(), 3);
}

#[cfg(feature = "pin-emit")]
#[test]
fn contradictory_duplicates_are_refused_in_either_order() {
    let mut tools = observed(&packs());
    let mut altered = tools[0].clone();
    altered.labels.carries_data_out = !altered.labels.carries_data_out;
    tools.push(altered);
    let forward = emit(&tools);
    tools.reverse();
    let backward = emit(&tools);
    for result in [forward, backward] {
        match result {
            Err(DocumentError::ContradictoryDuplicate { tool }) => assert_eq!(tool, TOOL_READ),
            other => panic!(
                "two labels for one tool must not resolve to whichever came first, got {other:?}"
            ),
        }
    }
}

#[cfg(feature = "pin-emit")]
#[test]
fn provenance_survives_the_lock() {
    let locked = emit(&observed(&packs())).expect("the observation pins");
    let read = locked
        .entries()
        .iter()
        .find(|entry| entry.tool == TOOL_READ)
        .expect("fs.read is locked");
    assert_eq!(read.provenance, curated());
    assert!(!read.labels.reads_untrusted);
    assert!(!read.labels.carries_data_out);

    let written = locked
        .entries()
        .iter()
        .find(|entry| entry.tool == TOOL_WRITE)
        .expect("fs.write is locked");
    assert!(!written.labels.reads_untrusted);
    assert!(written.labels.carries_data_out);

    let assumed = locked
        .entries()
        .iter()
        .find(|entry| entry.tool == TOOL_NOTES)
        .expect("notes.lookup is locked");
    assert_eq!(assumed.provenance, Provenance::Assumed);
    assert_eq!(assumed.labels, ToolLabels::RESTRICTIVE);
}

#[cfg(feature = "pin-emit")]
#[test]
fn an_empty_catalog_cannot_be_pinned() {
    assert!(matches!(emit(&[]), Err(DocumentError::Empty)));
}

#[cfg(feature = "pin-emit")]
#[test]
fn a_written_pin_loads_back_to_the_same_hash() {
    let emitted = emit(&observed(&packs())).expect("the observation pins");
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("emitted.pin");
    write(&emitted, &path).expect("the pin is written");
    let loaded = Lock::load(&path).expect("the written pin loads");
    assert_eq!(
        emitted.hash().expect("the pin encodes"),
        loaded.hash().expect("the pin encodes")
    );
    assert_eq!(verify(&loaded, &observed(&packs())), Ok(()));
}
