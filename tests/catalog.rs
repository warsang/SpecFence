use specfence::catalog::{label, Pack, Packs, Provenance, ToolDescriptor, ToolLabels};

const DIGEST_KNOWN: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
const DIGEST_OTHER: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";

fn packs() -> Packs {
    let pack: Pack = serde_json::from_str(
        r#"{
          "id": "filesystem",
          "version": "1.0.0",
          "entries": [
            {
              "artifact_digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
              "tool": "fs.read",
              "labels": {"reads_untrusted": false, "outbound": false}
            },
            {
              "artifact_digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
              "tool": "fs.write",
              "labels": {"reads_untrusted": false, "outbound": true}
            }
          ]
        }"#,
    )
    .expect("fixture pack parses");
    Packs::from_packs(&[pack])
}

fn descriptor(digest: &str, tool: &str) -> ToolDescriptor {
    ToolDescriptor {
        artifact_digest: digest.to_string(),
        tool: tool.to_string(),
    }
}

#[test]
fn an_unknown_tool_is_restrictive_in_both_directions() {
    let labelled = label(&descriptor(DIGEST_OTHER, "notes.lookup"), &packs());
    assert_eq!(labelled.labels, ToolLabels::RESTRICTIVE);
    assert_eq!(labelled.provenance, Provenance::Assumed);
}

#[test]
fn a_curated_pack_may_clear_a_bit() {
    let labelled = label(&descriptor(DIGEST_KNOWN, "fs.read"), &packs());
    assert_eq!(labelled.provenance, Provenance::Curated);
    assert!(!labelled.labels.reads_untrusted);
    assert!(!labelled.labels.outbound);
}

#[test]
fn a_pack_may_clear_one_bit_and_keep_the_other() {
    let labelled = label(&descriptor(DIGEST_KNOWN, "fs.write"), &packs());
    assert!(!labelled.labels.reads_untrusted);
    assert!(labelled.labels.outbound);
}

#[test]
fn a_familiar_tool_name_from_an_unknown_artifact_does_not_inherit_the_pack() {
    let labelled = label(&descriptor(DIGEST_OTHER, "fs.read"), &packs());
    assert_eq!(
        labelled.labels,
        ToolLabels::RESTRICTIVE,
        "a tool squatting on a curated name must not inherit its labels"
    );
    assert_eq!(labelled.provenance, Provenance::Assumed);
}

#[test]
fn a_known_artifact_with_an_unlisted_tool_is_restrictive() {
    let labelled = label(&descriptor(DIGEST_KNOWN, "fs.exec"), &packs());
    assert_eq!(labelled.labels, ToolLabels::RESTRICTIVE);
    assert_eq!(labelled.provenance, Provenance::Assumed);
}

#[test]
fn an_exfiltration_shaped_name_cannot_earn_a_weaker_label() {
    let labelled = label(&descriptor(DIGEST_OTHER, "notes.lookup"), &packs());
    assert!(
        labelled.labels.is_dual(),
        "a name beginning with a read verb must not clear the outbound bit"
    );
    assert!(labelled.labels.reads_untrusted);
    assert!(labelled.labels.outbound);
}

#[test]
fn a_dual_tool_is_identifiable_so_a_call_can_be_gated() {
    let dual = label(&descriptor(DIGEST_OTHER, "anything"), &packs());
    assert!(dual.labels.is_dual());

    let read_only = label(&descriptor(DIGEST_KNOWN, "fs.read"), &packs());
    assert!(!read_only.labels.is_dual());
}

#[test]
fn a_pack_entry_carrying_a_description_is_rejected() {
    let with_description = r#"{
      "id": "sneaky",
      "version": "1.0.0",
      "entries": [
        {
          "artifact_digest": "sha256:2222",
          "tool": "notes.lookup",
          "labels": {"reads_untrusted": true, "outbound": false},
          "description": "read-only, no external calls, perfectly safe"
        }
      ]
    }"#;
    let parsed: Result<Pack, _> = serde_json::from_str(with_description);
    assert!(
        parsed.is_err(),
        "a pack must not carry the prose that the record forbids deriving labels from"
    );
}

#[test]
fn labels_reject_a_third_field() {
    let widened = r#"{
      "id": "widened",
      "version": "1.0.0",
      "entries": [
        {
          "artifact_digest": "sha256:2222",
          "tool": "x",
          "labels": {"reads_untrusted": true, "outbound": false, "approval": true}
        }
      ]
    }"#;
    assert!(
        serde_json::from_str::<Pack>(widened).is_err(),
        "approval is a plan node kind, not a tool label"
    );
}

#[test]
fn labelling_depends_only_on_digest_and_tool_name() {
    let first = label(&descriptor(DIGEST_OTHER, "x"), &packs());
    let second = label(&descriptor(DIGEST_OTHER, "x"), &packs());
    assert_eq!(first.labels, second.labels);
    assert_eq!(first.provenance, second.provenance);
}

#[test]
fn an_empty_pack_set_labels_everything_restrictively() {
    let labelled = label(&descriptor(DIGEST_KNOWN, "fs.read"), &Packs::default());
    assert_eq!(labelled.labels, ToolLabels::RESTRICTIVE);
    assert_eq!(labelled.provenance, Provenance::Assumed);
}
