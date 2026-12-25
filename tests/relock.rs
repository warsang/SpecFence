use specfence::catalog::{label, ArtifactDigest, Pack, PackEntry, Packs, Tier, ToolDescriptor, ToolLabels};
use specfence::lock::Lock;
use specfence::relock::{diff, relabel, ChangeKind};

const ARTIFACT: &[u8] = b"the artifact a tool ships in";
// The tool names are spelled once so the diff tests and any sibling test cannot drift apart.
const READ_TOOL: &str = "fs.read_text";
const SEND_TOOL: &str = "gmail.send";

fn digest() -> ArtifactDigest {
    ArtifactDigest::of_bytes(ARTIFACT)
}

fn pack(id: &str, version: &str, entries: Vec<PackEntry>) -> Pack {
    Pack {
        id: id.to_string(),
        version: version.to_string(),
        entries,
    }
}

fn entry(tool: &str, reads_untrusted: bool, carries_data_out: bool) -> PackEntry {
    PackEntry {
        artifact_digest: digest(),
        tool: tool.to_string(),
        labels: ToolLabels {
            reads_untrusted,
            carries_data_out,
        },
    }
}

fn descriptor(tool: &str) -> ToolDescriptor {
    ToolDescriptor {
        artifact_digest: digest(),
        tool: tool.to_string(),
    }
}

fn lock_for(packs: &[Pack], tools: &[&str]) -> Lock {
    let resolver = Packs::try_from_packs(packs).expect("the pack set resolves");
    let described: Vec<ToolDescriptor> = tools.iter().map(|tool| descriptor(tool)).collect();
    Lock::from_labelled(&relabel(&described, &resolver)).expect("the pin is not empty")
}

#[test]
fn the_first_pin_lists_every_tool_as_added_with_its_tier() {
    let packs = [pack("curated", "1.0.0", vec![entry(READ_TOOL, true, false)])];
    let next = lock_for(&packs, &[READ_TOOL, "unknown.tool"]);

    let changes = diff(None, &next);

    assert_eq!(changes.len(), 2, "both tools are additions");
    assert!(changes.iter().all(|change| change.kind == ChangeKind::Added));
    let behind_a_pack = changes
        .iter()
        .find(|change| change.tool == READ_TOOL)
        .expect("the curated tool is listed");
    assert_eq!(behind_a_pack.tier, Tier::Curated);
    assert!(
        behind_a_pack.render().contains("[tier 1 curated]"),
        "the line names the tier that assigned it: {}",
        behind_a_pack.render()
    );
    let guessed = changes
        .iter()
        .find(|change| change.tool == "unknown.tool")
        .expect("the unrecognised tool is listed");
    assert_eq!(guessed.tier, Tier::Unrecognised);
    assert!(guessed.render().contains("[tier 3 unrecognised]"));
}

#[test]
fn an_unchanged_pack_set_produces_no_rows() {
    let packs = [pack("curated", "1.0.0", vec![entry(READ_TOOL, true, false)])];
    let before = lock_for(&packs, &[READ_TOOL]);
    let after = lock_for(&packs, &[READ_TOOL]);

    assert!(diff(Some(&before), &after).is_empty());
}

#[test]
fn a_label_that_moves_is_reported_as_changed_with_both_sides() {
    let before = [pack("curated", "1.0.0", vec![entry(READ_TOOL, true, false)])];
    let after = [pack("curated", "1.0.0", vec![entry(READ_TOOL, true, true)])];
    let old = lock_for(&before, &[READ_TOOL]);
    let new = lock_for(&after, &[READ_TOOL]);

    let changes = diff(Some(&old), &new);

    assert_eq!(changes.len(), 1, "one tool, one row");
    let change = &changes[0];
    assert_eq!(change.kind, ChangeKind::Changed);
    assert!(
        change.detail.contains("reads=true out=false -> reads=true out=true"),
        "the row shows both sides: {}",
        change.detail
    );
}

#[test]
fn a_pack_version_bump_is_a_change_even_when_the_bits_are_identical() {
    let before = [pack("curated", "1.0.0", vec![entry(SEND_TOOL, false, true)])];
    let after = [pack("curated", "1.1.0", vec![entry(SEND_TOOL, false, true)])];
    let old = lock_for(&before, &[SEND_TOOL]);
    let new = lock_for(&after, &[SEND_TOOL]);

    let changes = diff(Some(&old), &new);

    assert_eq!(changes.len(), 1, "the pin moved even though the verdict did not");
    assert_eq!(changes[0].kind, ChangeKind::Changed);
    assert!(
        changes[0].detail.contains("curated@1.0.0 -> curated@1.1.0"),
        "the row names the old and the new pack: {}",
        changes[0].detail
    );
}

#[test]
fn a_tool_that_leaves_the_packs_is_reported_as_removed() {
    let before = [
        pack("curated", "1.0.0", vec![entry(READ_TOOL, true, false)]),
        pack("other", "2.0.0", vec![entry("gone.tool", false, true)]),
    ];
    let after = [pack("curated", "1.0.0", vec![entry(READ_TOOL, true, false)])];
    let old = lock_for(&before, &[READ_TOOL, "gone.tool"]);
    let new = lock_for(&after, &[READ_TOOL]);

    let changes = diff(Some(&old), &new);

    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, ChangeKind::Removed);
    assert_eq!(changes[0].tool, "gone.tool");
    assert!(changes[0].render().starts_with('-'), "removals read as a patch removal");
}

#[test]
fn the_rows_are_sorted_so_two_runs_print_the_same_order() {
    let packs = [
        pack(
            "curated",
            "1.0.0",
            vec![entry("zed.tool", false, true), entry("alpha.tool", true, false)],
        ),
    ];
    let next = lock_for(&packs, &["zed.tool", "alpha.tool"]);

    let rendered: Vec<String> = diff(None, &next).iter().map(|change| change.render()).collect();

    let tools: Vec<&str> = rendered
        .iter()
        .map(|line| line.split(' ').nth(1).expect("a tool name follows the mark"))
        .collect();
    assert_eq!(tools, ["alpha.tool", "zed.tool"]);
}

#[test]
fn labelling_is_the_same_however_the_packs_are_ordered() {
    let first = entry(READ_TOOL, true, false);
    let second = entry(SEND_TOOL, false, true);
    let forward = [pack("a", "1.0.0", vec![first.clone()]), pack("b", "1.0.0", vec![second.clone()])];
    let backward = [pack("b", "1.0.0", vec![second]), pack("a", "1.0.0", vec![first])];

    let described = [descriptor(READ_TOOL), descriptor(SEND_TOOL)];
    let forward_resolver = Packs::try_from_packs(&forward).expect("resolves");
    let backward_resolver = Packs::try_from_packs(&backward).expect("resolves");

    let one: Vec<_> = described.iter().map(|d| label(d, &forward_resolver)).collect();
    let two: Vec<_> = described.iter().map(|d| label(d, &backward_resolver)).collect();

    assert_eq!(one, two, "pack order must not decide a label");
    assert_eq!(
        Lock::from_labelled(&one).expect("pins").hash().expect("hashes"),
        Lock::from_labelled(&two).expect("pins").hash().expect("hashes"),
    );
}
