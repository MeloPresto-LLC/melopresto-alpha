// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Score's header pitch edit (`KERN-012`): a person types a pitch
//! name on the staff header's tonic pitch label, and the piece's initial
//! Reference Pitch is solved back from it; the key changes stay as they are.
//! These facts were asserted against the Kernel's own header pitch edit
//! (`melo_api::melo_staff_header_pitch_edit_v3_json` and the core's
//! `initial_for_header_pitch`) until 2026-11-19, when the rule moved into this
//! crate; each assertion drives the bridge operation as the Score does.
use serde_json::{json, Value};
use std::ffi::{CStr, CString};

const HEADER: &str = "staff-header-tonic-pitch";

fn call(request: &Value) -> Value {
    let text = CString::new(request.to_string()).unwrap();
    let pointer = melo_musescore_bridge::melo_musescore_bridge_request(text.as_ptr());
    let reply = unsafe { CStr::from_ptr(pointer) }.to_str().unwrap().to_string();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(pointer) };
    serde_json::from_str(&reply).unwrap()
}

fn edit(state: &Value, role: &str, period_index: i32, pitch: &str) -> Value {
    call(&json!({"abi": 2, "op": "header_pitch_edit", "state": state, "role": role, "period_index": period_index, "pitch": pitch}))
}

/// The edited reference timeline of a successful edit.
fn timeline(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    serde_json::from_str(reply["result"].as_str().unwrap()).unwrap()
}

fn label(state: &Value, period_index: i32) -> Value {
    serde_json::from_str(&melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(&state.to_string(), period_index).unwrap()).unwrap()
}

/// A Do-mode staff on the White Notes read at 7/8, just after a key change of
/// a major sixth up (`-1` period, `+3` generators) from Re0 = D4: its Do is A4.
fn request(generator: f64) -> Value {
    json!({
        "schema": "melostaff-request-v3",
        "configuration": {
            "schema": "melostaff-v3",
            "scale": ["M2", "m2", "M2", "M2", "M2", "m2", "M2"],
            "collection_rotation": 0,
            "mode_rotation": 0,
            "generator_cents": generator,
            "period_cents": 1200.0,
            "embedding": {"large_steps": 5, "small_steps": 2},
            "extent": {"lower": {"nPer": 1, "nGen": -2}, "upper": {"nPer": 2, "nGen": -2}},
            "tonic_ambit": "tonic-bounded"
        },
        "reference_timeline": {
            "schema": "melostaff-reference-v1",
            "initial": {"step": "D", "alter": 0, "octave": 4},
            "events": [{"at": {"numerator": 7, "denominator": 8}, "interval": {"nPer": -1, "nGen": 3}}]
        },
        "at": {"numerator": 7, "denominator": 8},
        "initial_generator_cents": generator,
        "initial_period_cents": 1200.0,
        "tunings": []
    })
}

#[test]
fn header_edit_revises_only_initial_pitch_and_rejects_indicator_role() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let mut state = request(generator);
        let original = state.clone();
        for (name, step, alter) in [("Bb4", "E", -1), ("A4", "D", 0), ("A#4", "D", 1)] {
            let root = timeline(edit(&state, HEADER, 0, name));
            assert_eq!(root["initial"], json!({"step": step, "alter": alter, "octave": 4}));
            assert_eq!(root["events"], original["reference_timeline"]["events"]);
            state["reference_timeline"] = root;
        }
        for role in ["key-change-pitch", "text", "", "staff-header"] {
            let refused = edit(&state, role, 0, "C5");
            assert_eq!(refused["ok"], false);
            assert_eq!(
                refused["error"],
                "Only a staff-header tonic-pitch label can edit the initial pitch. Key-change pitch annotations are read-only."
            );
            assert!(refused.get("code").is_none(), "the Score's own sentence carries no code: {refused}");
        }
        assert_eq!(edit(&state, HEADER, 0, "64")["ok"], false);
    }
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let state = request(generator);
        let shown = label(&state, 0);
        let unchanged = timeline(edit(&state, HEADER, 0, shown["label"].as_str().unwrap()));
        assert_eq!(unchanged, state["reference_timeline"]);
    }
}

#[test]
fn a_later_header_edit_solves_the_initial_spelling_without_editing_events() {
    // The later Do is A4. Typing B-flat 4 makes the initial Re E-flat 4.
    let state = request(700.0);
    assert_eq!(label(&state, 0)["label"], "A4");
    let proposed = timeline(edit(&state, HEADER, 0, "B♭4"));
    assert_eq!(proposed["initial"], json!({"step": "E", "alter": -1, "octave": 4}));
    assert_eq!(proposed["events"], state["reference_timeline"]["events"]);
    // A header one period lower names the same initial reference.
    assert_eq!(label(&state, -1)["label"], "A3");
    assert_eq!(timeline(edit(&state, HEADER, -1, "B♭3"))["initial"], proposed["initial"]);
    // The typed name revises only Re0's spelling; it imposes no conventional
    // frequency on a note in another tuning.
    for generator in [4800.0 / 7.0, 720.0] {
        assert_eq!(timeline(edit(&request(generator), HEADER, 0, "B♭4"))["initial"], proposed["initial"]);
    }
}

#[test]
fn the_score_reads_conventional_pitch_names_and_refuses_other_text() {
    // The edit names Do, a perfect fifth above the initial Re once the key
    // change of a major sixth is counted; each spelling keeps its letter.
    let state = request(700.0);
    for (typed, initial) in [
        ("C4", json!({"step": "F", "alter": 0, "octave": 3})),
        ("A4", json!({"step": "D", "alter": 0, "octave": 4})),
        ("B#3", json!({"step": "E", "alter": 1, "octave": 3})),
        ("Cb4", json!({"step": "F", "alter": -1, "octave": 3})),
        ("C##4", json!({"step": "F", "alter": 2, "octave": 3})),
        ("cx4", json!({"step": "F", "alter": 2, "octave": 3})),
        ("Dbb4", json!({"step": "G", "alter": -2, "octave": 3})),
        (" d𝄫4 ", json!({"step": "G", "alter": -2, "octave": 3})),
        ("C♮-2", json!({"step": "F", "alter": 0, "octave": -3})),
        ("C10", json!({"step": "F", "alter": 0, "octave": 9})),
    ] {
        assert_eq!(timeline(edit(&state, HEADER, 0, typed))["initial"], initial, "{typed}");
    }
    for (typed, sentence) in [
        ("", Some("Enter a pitch name, for example C4. Middle C = C4.")),
        ("C", Some("A pitch name needs an octave. Middle C = C4.")),
        ("C###4", Some("Use a natural, single accidental or double accidental pitch name.")),
        ("Cb#4", Some("Use a natural, single accidental or double accidental pitch name.")),
        ("C 4", Some("Use a natural, single accidental or double accidental pitch name.")),
        ("C4junk", Some("Invalid octave. Middle C = C4.")),
        ("C999999999999999", Some("Invalid octave. Middle C = C4.")),
        ("64", None),
        ("H4", None),
        ("C9999", None),
    ] {
        let refused = edit(&state, HEADER, 0, typed);
        assert_eq!(refused["ok"], false, "{typed}: {refused}");
        match sentence {
            // A sentence of the Score's reader carries no code.
            Some(sentence) => {
                assert_eq!(refused["error"], sentence, "{typed}");
                assert!(refused.get("code").is_none(), "{typed}: {refused}");
            }
            // Whether a read name names a pitch, melo-api decides, with its code.
            None => assert!(refused["code"].as_str().unwrap().starts_with("staff."), "{typed}: {refused}"),
        }
    }
}

#[test]
fn a_typed_name_that_moves_a_later_key_change_out_of_range_is_refused() {
    // A key change after the state's time that leaves the pitch range with
    // the new initial pitch refuses the whole edit, not part of it.
    let mut state = request(700.0);
    state["reference_timeline"]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"at": {"numerator": 2, "denominator": 1}, "interval": {"nPer": 1010, "nGen": 0}}));
    assert_eq!(edit(&state, HEADER, 0, "B♭4")["ok"], true);
    let refused = edit(&state, HEADER, 0, "C14");
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(refused["code"].is_string(), "{refused}");
}
