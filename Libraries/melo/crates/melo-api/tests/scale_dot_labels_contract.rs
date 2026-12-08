// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Every displayed scale-dot occurrence names one lattice note.
use melo_api::{melo_staff_state_v1_scale_dot_labels_json, note_name_display_label};
use serde_json::{json, Value};
const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{
    "scale": ["M2","m2","M2","M2","M2","m2","M2"],
    "collection_rotation": 0, "mode_rotation": 0,
    "generator_cents": 700.0, "period_cents": 1200.0,
    "embedding": {"large_steps": 5, "small_steps": 2},
    "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

fn rows(state: &str, pack: &str, lo: f64, hi: f64) -> Vec<Value> {
    serde_json::from_str(&melo_staff_state_v1_scale_dot_labels_json(state, pack, lo, hi).unwrap()).unwrap()
}
fn names(rows: &[Value]) -> Vec<&str> {
    rows.iter().flat_map(|s| s["members"].as_array().unwrap()).map(|m| m["label"].as_str().unwrap()).collect()
}
#[test]
fn each_displayed_dot_has_a_full_note_identity() {
    let r = rows(STATE, "melo-canonical-solfa", 0., 1200.);
    assert_eq!(names(&r), ["Do₀", "Re₀", "Mi₀", "Fa₀", "So₀", "La₀", "Ti₀", "Do₁"]);
    assert_eq!(r.first().unwrap()["cents"], 0.);
    assert_eq!(r.last().unwrap()["cents"], 1200.);
    for row in &r { for m in row["members"].as_array().unwrap() {
        assert!(m["nPer"].is_i64());
        assert_eq!(m["label"], note_name_display_label(m["nPer"].as_i64().unwrap() as i32, m["nGen"].as_i64().unwrap() as i32, "melo-canonical-solfa").unwrap());
    }}
}
#[test]
fn negative_and_multi_digit_octaves_and_closed_boundaries() {
    let r = rows(STATE, "melo-canonical-solfa", -1200., 1200.);
    assert_eq!(names(&r).iter().filter(|n| n.starts_with("Do")).copied().collect::<Vec<_>>(), ["Do₋₁", "Do₀", "Do₁"]);
    assert_eq!(names(&rows(STATE, "melo-canonical-solfa", -12000., -12000.)), ["Do₋₁₀"]);
    assert_eq!(names(&rows(STATE, "melo-canonical-solfa", 12000., 12000.)), ["Do₁₀"]);
}
#[test]
fn coincident_members_keep_their_structural_identities() {
    let mut state: Value = serde_json::from_str(STATE).unwrap();
    for g in [1200.*4./7., 690., 700., 719.99, 720.] {
        state["configuration"]["generator_cents"] = json!(g);
        state["initial_generator_cents"] = json!(g);
        let r = rows(&state.to_string(), "melo-canonical-solfa", 0., 1200.);
        let ns = names(&r);
        assert!(ns.contains(&"Do₀") && ns.contains(&"Ti₀") && ns.contains(&"Do₁"));
        if g == 720. {
            assert_eq!(names(&[r.last().unwrap().clone()]), ["Do₁", "Ti₀"]);
            assert!(r.iter().any(|row| names(&[row.clone()]) == ["Mi₀", "Fa₀"]));
            assert!(names(&[r[0].clone()]).contains(&"Ti₋₁"));
        }
    }
}
#[test]
fn all_classes_and_naming_packs_use_the_same_note_formatter() {
    let mut state: Value = serde_json::from_str(STATE).unwrap();
    let mut classes = std::collections::BTreeSet::new();
    for rotation in -14..=14 {
        state["configuration"]["collection_rotation"] = json!(rotation);
        for pack in ["melo-canonical-solfa", "jale-german", "slendro", "western-letter"] {
            for row in rows(&state.to_string(), pack, -1200., 1200.) {
                for m in row["members"].as_array().unwrap() {
                    let p = m["nPer"].as_i64().unwrap() as i32;
                    let g = m["nGen"].as_i64().unwrap() as i32;
                    classes.insert(g);
                    assert_eq!(m["label"], note_name_display_label(p, g, pack).unwrap());
                    assert!(m.get("side").is_none());
                }
            }
        }
    }
    assert_eq!(classes.len(), 35);
}
#[test]
fn reference_pitch_and_mode_do_not_rename_the_same_notes() {
    let base = rows(STATE, "jale-german", -1200., 1200.);
    let mut state: Value = serde_json::from_str(STATE).unwrap();
    state["reference_timeline"]["initial"] = json!({"step":"B","alter":0,"octave":3});
    for mode in 0..7 {
        state["configuration"]["mode_rotation"] = json!(mode);
        assert_eq!(rows(&state.to_string(), "jale-german", -1200., 1200.), base);
    }
}
#[test]
fn malformed_requests_are_refused() {
    for (lo,hi) in [(1.,0.), (f64::NAN,1.), (0.,f64::INFINITY)] {
        assert!(melo_staff_state_v1_scale_dot_labels_json(STATE, "melo-canonical-solfa", lo, hi).is_err());
    }
    assert!(melo_staff_state_v1_scale_dot_labels_json("{", "melo-canonical-solfa", 0.,1200.).is_err());
    assert!(melo_staff_state_v1_scale_dot_labels_json(STATE, "missing", 0.,1200.).unwrap_err().to_string().contains("unknown note-label pack"));
}
