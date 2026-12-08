// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A note-label pack's display name (owner answer 1a, 2026-11-27): MeloPresto
//! Score's "Note-class names:" box shows each note-name set by the name its
//! pack gives itself, and the Kernel supplies that name (`KERN-016`).

use melo_api::{note_label_pack_display_name, note_label_pack_ids};

#[test]
fn a_pack_is_named_by_its_display_name() {
    assert_eq!(note_label_pack_display_name("slendro").unwrap(), "Slendro");
    assert_eq!(
        note_label_pack_display_name("jale-german").unwrap(),
        "German Jale (M\u{fc}nnich)"
    );
    assert_eq!(
        note_label_pack_display_name("melo-canonical-solfa").unwrap(),
        "MeloPresto canonical solfa"
    );
}

#[test]
fn every_listed_pack_has_a_display_name() {
    for id in note_label_pack_ids() {
        let name = note_label_pack_display_name(&id).unwrap();
        assert!(!name.trim().is_empty(), "{id} has an empty display name");
    }
}

#[test]
fn an_unknown_pack_is_refused() {
    let error = note_label_pack_display_name("no-such-pack").expect_err("a refusal");
    assert_eq!(error.code_text(), "labels.pack.unknown");
    assert_eq!(error.field("pack_id"), Some(&serde_json::json!("no-such-pack")));
    assert_eq!(error.message(), "unknown note-label pack: no-such-pack");
}
