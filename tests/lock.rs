mod support;

use specfence::catalog::{label, lock, verify, LabelledTool, Lock, LockError, Packs, Provenance, ToolDescriptor, ToolLabels};
use support::{
    descriptor, digest_of, entry, filesystem_pack, pack, packs, packs_of, ARTIFACT_FS,
    ARTIFACT_NOTES, PACK_ID, PACK_VERSION, TOOL_NOTES, TOOL_READ, TOOL_WRITE,
};

fn descriptors() -> Vec<ToolDescriptor> {
    vec![
        descriptor(ARTIFACT_FS, TOOL_READ),
        descriptor(ARTIFACT_FS, TOOL_WRITE),
        descriptor(ARTIFACT_NOTES, TOOL_NOTES),
    ]
}

fn tools_of(packs: &Packs) -> Vec<LabelledTool> {
    descriptors()
        .iter()
        .map(|descriptor| label(descriptor, packs))
        .collect()
}

fn tools() -> Vec<LabelledTool> {
    tools_of(&packs())
}

fn locked() -> Lock {
    lock(&tools())
}

#[test]
fn lock_is_ordered_and_repeatable() {
    let first = locked();
    let reversed = {
        let mut tools = tools();
        tools.reverse();
        lock(&tools)
    };
    assert_eq!(
        first, reversed,
        "lock order must not depend on discovery order"
    );
    assert_eq!(
        first.hash().expect("the pin encodes"),
        reversed.hash().expect("the pin encodes")
    );
}

#[test]
fn duplicate_descriptors_are_collapsed() {
    let read = label(&descriptor(ARTIFACT_FS, TOOL_READ), &packs());
    let doubled = lock(&[read.clone(), read]);
    assert_eq!(doubled.entries.len(), 1);
}

#[test]
fn a_pack_written_out_by_hand_pins_the_same_tools() {
    let by_hand = pack(
        PACK_ID,
        PACK_VERSION,
        vec![
            entry(ARTIFACT_FS, TOOL_READ, false, false),
            entry(ARTIFACT_FS, TOOL_WRITE, false, true),
        ],
    );
    let declared = packs_of(&[filesystem_pack()]);
    let handwritten = packs_of(&[by_hand]);
    assert_eq!(
        lock(&tools_of(&declared)),
        lock(&tools_of(&handwritten)),
        "the shared fixture and the pack it names are the same pack"
    );
}

#[test]
fn provenance_survives_the_lock() {
    let locked = locked();
    let read = locked
        .entries
        .iter()
        .find(|entry| entry.tool == TOOL_READ)
        .expect("fs.read is locked");
    assert_eq!(
        read.provenance,
        Provenance::Curated {
            pack: PACK_ID.to_string(),
            version: PACK_VERSION.to_string(),
        }
    );
    assert!(!read.labels.reads_untrusted);
    assert!(!read.labels.carries_data_out);

    let write = locked
        .entries
        .iter()
        .find(|entry| entry.tool == TOOL_WRITE)
        .expect("fs.write is locked");
    assert!(!write.labels.reads_untrusted);
    assert!(write.labels.carries_data_out);

    let assumed = locked
        .entries
        .iter()
        .find(|entry| entry.tool == TOOL_NOTES)
        .expect("notes.lookup is locked");
    assert_eq!(assumed.provenance, Provenance::Assumed);
    assert_eq!(assumed.labels, ToolLabels::RESTRICTIVE);
}

#[test]
fn the_pin_names_the_artifact_it_was_locked_against() {
    let locked = locked();
    let read = locked
        .entries
        .iter()
        .find(|entry| entry.tool == TOOL_READ)
        .expect("fs.read is locked");
    assert_eq!(read.artifact_digest, digest_of(ARTIFACT_FS));
}

#[test]
fn a_matching_observation_verifies() {
    assert_eq!(verify(&locked(), &descriptors()), Ok(()));
}

#[test]
fn a_tool_that_appeared_after_locking_is_denied() {
    let mut observed = descriptors();
    observed.push(descriptor(ARTIFACT_NOTES, "notes.send"));
    match verify(&locked(), &observed) {
        Err(error) => {
            assert_eq!(error.code(), "CATALOG_MISMATCH");
            assert!(matches!(error, LockError::UnknownTool { .. }));
        }
        Ok(()) => panic!("a new tool must deny"),
    }
}

#[test]
fn a_tool_whose_artifact_changed_is_denied() {
    let mut observed = descriptors();
    let index = observed
        .iter()
        .position(|descriptor| descriptor.tool == TOOL_NOTES)
        .expect("notes.lookup is observed");
    observed[index] = descriptor(ARTIFACT_FS, TOOL_NOTES);
    match verify(&locked(), &observed) {
        Err(LockError::UnknownTool { tool, .. }) => assert_eq!(tool, TOOL_NOTES),
        other => panic!("a changed artifact must deny, got {other:?}"),
    }
}

#[test]
fn a_locked_tool_that_vanished_is_denied() {
    let mut observed = descriptors();
    observed.retain(|descriptor| descriptor.tool != TOOL_NOTES);
    match verify(&locked(), &observed) {
        Err(LockError::MissingTool { tool, .. }) => assert_eq!(tool, TOOL_NOTES),
        other => panic!("a removed tool must deny, got {other:?}"),
    }
}

#[test]
fn the_lock_hash_changes_when_a_label_changes() {
    let base = locked();
    let mut altered = base.clone();
    let index = altered
        .entries
        .iter()
        .position(|entry| entry.tool == TOOL_NOTES)
        .expect("notes.lookup is locked");
    altered.entries[index].labels.carries_data_out = false;
    assert_ne!(
        base.hash().expect("the pin encodes"),
        altered.hash().expect("the pin encodes")
    );
}

#[test]
fn the_lock_hash_is_stable_across_a_serialisation_round_trip() {
    let base = locked();
    let serialised = serde_json::to_string(&base).expect("serialises");
    let reparsed: Lock = serde_json::from_str(&serialised).expect("reparses");
    assert_eq!(
        base.hash().expect("the pin encodes"),
        reparsed.hash().expect("the pin encodes")
    );
}
