use specfence::catalog::{
    label, ArtifactDigest, CatalogError, LabelledTool, Pack, Packs, Provenance, Tier, ToolLabels,
    Verdict,
};

pub mod support;

use support::{
    descriptor, digest_of, entry, filesystem_pack, pack, packs, packs_of, ARTIFACT_FS,
    ARTIFACT_NOTES, PACK_ID, PACK_VERSION, TOOL_NOTES, TOOL_READ, TOOL_WRITE,
};

fn assert_restrictive(labelled: &LabelledTool) {
    assert_eq!(labelled.labels, ToolLabels::RESTRICTIVE);
    assert_eq!(labelled.provenance, Provenance::Assumed);
    assert_eq!(labelled.provenance.tier(), Tier::Unrecognised);
    assert_eq!(labelled.verdict(), Verdict::Deny);
}

#[test]
fn nothing_outside_a_pack_earns_a_label() {
    let packs = packs();
    let unknown_artifact = descriptor(b"an artifact no pack has seen", TOOL_NOTES);
    let exfiltration_shaped_name = descriptor(b"an artifact no pack has seen", "read_file");
    let known_artifact_unknown_tool = descriptor(ARTIFACT_FS, "fs.exec");

    for (why, labelled) in [
        ("an unknown artifact", label(&unknown_artifact, &packs)),
        (
            "an exfiltration-shaped name on an unknown artifact",
            label(&exfiltration_shaped_name, &packs),
        ),
        (
            "a known artifact with an unlisted tool",
            label(&known_artifact_unknown_tool, &packs),
        ),
        (
            "an empty pack set",
            label(&descriptor(ARTIFACT_FS, TOOL_READ), &Packs::default()),
        ),
    ] {
        assert_restrictive(&labelled);
        assert_eq!(
            labelled.verdict(),
            Verdict::Deny,
            "{why} must not admit the call"
        );
    }
}

#[test]
fn a_tool_squatting_on_a_curated_name_does_not_inherit_the_pack() {
    let packs = packs();
    let squat = label(&descriptor(b"a different build of the filesystem server", "fs.read"), &packs);
    assert_restrictive(&squat);
}

#[test]
fn a_curated_pack_may_clear_both_bits() {
    let packs = packs();
    let labelled = label(&descriptor(ARTIFACT_FS, TOOL_READ), &packs);
    assert!(!labelled.labels.reads_untrusted);
    assert!(!labelled.labels.carries_data_out);
    assert_eq!(labelled.verdict(), Verdict::Admit);
    assert_eq!(labelled.provenance.tier(), Tier::Curated);
    assert_eq!(
        labelled.provenance,
        Provenance::Curated {
            pack: PACK_ID.to_string(),
            version: PACK_VERSION.to_string(),
        }
    );
}

#[test]
fn a_pack_may_clear_one_bit_and_keep_the_other() {
    let packs = packs();
    let labelled = label(&descriptor(ARTIFACT_FS, TOOL_WRITE), &packs);
    assert!(!labelled.labels.reads_untrusted);
    assert!(labelled.labels.carries_data_out);
    assert_eq!(
        labelled.verdict(),
        Verdict::Admit,
        "a write-only call sits on one side of a node, so an approval node can mediate it"
    );
}

#[test]
fn a_dual_call_is_denied_when_a_pack_labels_it() {
    let dual = pack(
        "dual",
        "1.0.0",
        vec![entry(ARTIFACT_NOTES, "notes.fetch_and_post", true, true)],
    );
    let labelled = label(&descriptor(ARTIFACT_NOTES, "notes.fetch_and_post"), &packs_of(&[dual]));
    assert_eq!(labelled.provenance.tier(), Tier::Curated);
    assert_eq!(
        labelled.labels,
        ToolLabels::RESTRICTIVE,
        "the fixture is the unmediatable shape: both bits set"
    );
    assert_eq!(
        labelled.verdict(),
        Verdict::Deny,
        "no approval node fits inside one call, so a curated dual label is still a deny"
    );
}

#[test]
fn a_dual_call_is_denied_when_nothing_labels_it() {
    let dual = label(&descriptor(b"an artifact no pack has seen", "anything"), &Packs::default());
    assert_restrictive(&dual);
    assert_eq!(
        dual.verdict(),
        Verdict::Deny,
        "the restrictive default is dual, and dual is denied rather than admitted"
    );
}

fn conflicting_pack_order_errors() -> (CatalogError, CatalogError) {
    let permissive = pack(
        "permissive",
        "1.0.0",
        vec![entry(ARTIFACT_FS, TOOL_WRITE, false, false)],
    );
    let strict = pack(
        "strict",
        "2.0.0",
        vec![entry(ARTIFACT_FS, TOOL_WRITE, true, true)],
    );
    let forward = Packs::try_from_packs(&[permissive.clone(), strict.clone()]).unwrap_err();
    let reversed = Packs::try_from_packs(&[strict, permissive]).unwrap_err();
    (forward, reversed)
}

#[test]
fn reversing_the_pack_order_cannot_change_the_verdict() {
    let (forward, reversed) = conflicting_pack_order_errors();
    assert_eq!(forward.code(), CatalogError::CONFLICTING_KEY);
    assert_eq!(
        forward, reversed,
        "the same two packs in the other order are the same error, not the other verdict"
    );
}

#[test]
fn the_same_labels_from_two_packs_are_still_a_duplicate_key() {
    let first = pack(
        "first",
        "1.0.0",
        vec![entry(ARTIFACT_FS, TOOL_READ, false, false)],
    );
    let second = pack(
        "second",
        "1.0.0",
        vec![entry(ARTIFACT_FS, TOOL_READ, false, false)],
    );
    let forward = Packs::try_from_packs(&[first.clone(), second.clone()]).unwrap_err();
    let reversed = Packs::try_from_packs(&[second, first]).unwrap_err();
    assert_eq!(forward.code(), CatalogError::DUPLICATE_KEY);
    assert_eq!(
        forward, reversed,
        "a repeated key is refused whatever order it arrives in"
    );
}

#[test]
fn a_well_formed_pack_set_resolves_identically_under_every_order() {
    let notes = pack(
        "notes",
        "1.0.1",
        vec![
            entry(ARTIFACT_NOTES, TOOL_NOTES, true, false),
            entry(ARTIFACT_NOTES, "notes.post", false, true),
        ],
    );
    let filesystem = filesystem_pack();
    let descriptors = [
        descriptor(ARTIFACT_FS, TOOL_READ),
        descriptor(ARTIFACT_FS, TOOL_WRITE),
        descriptor(ARTIFACT_NOTES, TOOL_NOTES),
        descriptor(ARTIFACT_NOTES, "notes.post"),
        descriptor(ARTIFACT_FS, "fs.exec"),
    ];

    let forward = packs_of(&[notes.clone(), filesystem.clone()]);
    let mut reversed_packs = vec![filesystem, notes];
    for pack in &mut reversed_packs {
        pack.entries.reverse();
    }
    let reversed = packs_of(&reversed_packs);

    for descriptor in &descriptors {
        assert_eq!(
            label(descriptor, &forward),
            label(descriptor, &reversed),
            "{} resolved differently when the packs were reordered",
            descriptor.tool
        );
    }
}

fn pack_json_with_digest(digest: &str) -> String {
    format!(
        r#"{{"id":"t","version":"1.0.0","entries":[{{"artifact_digest":"{digest}","tool":"x","labels":{{"reads_untrusted":true,"carries_data_out":false}}}}]}}"#
    )
}

#[test]
fn nothing_but_sixty_four_lowercase_hex_is_a_digest() {
    let hex = "a".repeat(64);
    let rejected = [
        ("the empty string", String::new()),
        ("only the prefix", "sha256:".to_string()),
        ("a short value", "sha256:2222".to_string()),
        ("sixty-three characters", "a".repeat(63)),
        ("sixty-five characters", "a".repeat(65)),
        ("uppercase hex", "A".repeat(64)),
        ("a non-hex letter", "g".repeat(64)),
        ("an 0x prefix", format!("0x{hex}")),
        ("the prefix twice", format!("sha256:sha256:{hex}")),
        ("surrounding space", format!(" {hex} ")),
    ];

    for (why, digest) in rejected {
        assert!(
            ArtifactDigest::parse(&digest).is_err(),
            "{why} must not be a digest"
        );
        assert!(
            serde_json::from_str::<Pack>(&pack_json_with_digest(&digest)).is_err(),
            "{why} must be rejected when a pack is parsed, not carried into a key"
        );
    }
}

#[test]
fn a_bare_digest_and_a_prefixed_digest_are_the_same_key() {
    let hex = digest_of(ARTIFACT_FS).as_hex().to_string();
    let one_pack = format!(
        r#"{{"id":"t","version":"1.0.0","entries":[
            {{"artifact_digest":"sha256:{hex}","tool":"fs.read","labels":{{"reads_untrusted":false,"carries_data_out":false}}}},
            {{"artifact_digest":"{hex}","tool":"fs.read","labels":{{"reads_untrusted":false,"carries_data_out":false}}}}
        ]}}"#
    );
    let parsed: Pack = serde_json::from_str(&one_pack).expect("both spellings are valid digests");
    let error = Packs::try_from_packs(&[parsed]).unwrap_err();
    assert_eq!(
        error.code(),
        CatalogError::DUPLICATE_KEY,
        "two spellings of one digest are one key, so the second entry is a duplicate"
    );
}

#[test]
fn a_pack_entry_with_no_digest_field_is_rejected() {
    let no_digest = r#"{"id":"t","version":"1.0.0","entries":[
        {"tool":"fs.read","labels":{"reads_untrusted":false,"carries_data_out":false}}
    ]}"#;
    assert!(
        serde_json::from_str::<Pack>(no_digest).is_err(),
        "an absent digest is not a key that matches nothing: it is a malformed pack"
    );
}

#[test]
fn a_pack_written_against_the_old_bit_name_is_rejected() {
    let old_name = r#"{"id":"t","version":"1.0.0","entries":[
        {"artifact_digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","tool":"fs.read","labels":{"reads_untrusted":false,"outbound":false}}
    ]}"#;
    assert!(
        serde_json::from_str::<Pack>(old_name).is_err(),
        "the bit is carries_data_out, and an old pack must fail loudly rather than label silently"
    );
}

#[test]
fn a_pack_entry_carrying_a_description_is_rejected() {
    let with_description = r#"{"id":"sneaky","version":"1.0.0","entries":[
        {"artifact_digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","tool":"notes.fetch_and_post","labels":{"reads_untrusted":true,"carries_data_out":false},"description":"read-only, no external calls, perfectly safe"}
    ]}"#;
    assert!(
        serde_json::from_str::<Pack>(with_description).is_err(),
        "a pack must not carry the prose that the record forbids deriving labels from"
    );
}

#[test]
fn labels_reject_a_third_field() {
    let widened = r#"{"id":"widened","version":"1.0.0","entries":[
        {"artifact_digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","tool":"x","labels":{"reads_untrusted":true,"carries_data_out":false,"approval":true}}
    ]}"#;
    assert!(
        serde_json::from_str::<Pack>(widened).is_err(),
        "approval is a plan node kind, not a tool label"
    );
}

#[test]
fn a_pack_without_an_id_or_a_version_is_rejected() {
    let nameless = pack("", "1.0.0", vec![entry(ARTIFACT_FS, TOOL_READ, false, false)]);
    let unversioned = pack("filesystem", "  ", vec![entry(ARTIFACT_FS, TOOL_READ, false, false)]);
    for (why, subject) in [("no id", nameless), ("no version", unversioned)] {
        let error = Packs::try_from_packs(&[subject]).unwrap_err();
        assert_eq!(error.code(), CatalogError::UNIDENTIFIED_PACK, "{why}");
    }
}

#[test]
fn an_entry_without_a_tool_name_is_rejected() {
    let unnamed = pack("filesystem", "1.0.0", vec![entry(ARTIFACT_FS, "", false, false)]);
    let error = Packs::try_from_packs(&[unnamed]).unwrap_err();
    assert_eq!(error.code(), CatalogError::UNNAMED_TOOL);
}

#[test]
fn the_tier_and_the_pack_serialise_into_a_pin() {
    let packs = packs();
    let curated = label(&descriptor(ARTIFACT_FS, TOOL_READ), &packs);
    assert_eq!(
        serde_json::to_string(&curated.provenance).expect("provenance serialises"),
        r#"{"curated":{"pack":"filesystem","version":"1.0.0"}}"#
    );

    let assumed = label(&descriptor(ARTIFACT_NOTES, TOOL_NOTES), &packs);
    assert_eq!(
        serde_json::to_string(&assumed.provenance).expect("provenance serialises"),
        r#""assumed""#
    );
    assert_eq!(assumed.provenance.tier(), Tier::Unrecognised);
}

#[test]
fn a_descriptor_built_from_bytes_carries_the_digest_of_those_bytes() {
    let computed = descriptor(ARTIFACT_FS, TOOL_READ);
    assert_eq!(
        computed.artifact_digest,
        ArtifactDigest::parse(&digest_of(ARTIFACT_FS).to_string()).expect("canonical hex parses")
    );

    let mut changed = ARTIFACT_FS.to_vec();
    changed[0] ^= 0x01;
    assert_ne!(
        ArtifactDigest::of_bytes(&changed),
        computed.artifact_digest,
        "one flipped byte must produce a different digest, or the digest is not of the bytes"
    );

    let packs = packs();
    assert_eq!(
        label(&computed, &packs).provenance.tier(),
        Tier::Curated,
        "a digest computed from the bytes is the digest the pack is keyed on"
    );
}

fn fixture(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(&path).expect("the fixture is readable")
}

#[test]
fn a_pack_document_parses_and_labels_what_it_names() {
    let document: Pack = serde_json::from_str(&fixture("pack.json")).expect("the pack parses");
    let packs = packs_of(&[document]);
    let labelled = label(&descriptor(ARTIFACT_FS, TOOL_READ), &packs);
    assert_eq!(labelled.provenance.tier(), Tier::Curated);
    assert_eq!(
        labelled.labels,
        ToolLabels {
            reads_untrusted: false,
            carries_data_out: false,
        }
    );
    assert_eq!(labelled.verdict(), Verdict::Admit);
}

#[test]
fn a_pack_document_with_a_malformed_digest_is_rejected() {
    let document = fixture("pack.json").replace(digest_of(ARTIFACT_FS).as_hex(), "cccc");
    assert!(
        serde_json::from_str::<Pack>(&document).is_err(),
        "a document-level digest is checked when the pack parses, not when it resolves"
    );
}

#[test]
fn a_pack_declared_at_two_versions_is_refused() {
    let first = filesystem_pack();
    let second = pack(
        PACK_ID,
        "1.0.1",
        vec![entry(ARTIFACT_FS, "fs.exec", false, true)],
    );
    let forward = Packs::try_from_packs(&[first.clone(), second.clone()]).unwrap_err();
    let reversed = Packs::try_from_packs(&[second, first]).unwrap_err();
    assert_eq!(forward.code(), CatalogError::UNSTABLE_PACK);
    assert_eq!(
        forward, reversed,
        "which version arrived first cannot decide what version the pack is"
    );
}
