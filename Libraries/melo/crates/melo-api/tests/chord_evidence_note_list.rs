// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

fn evidence(name: &str) -> Value {
    let naming = json!({"native_input": {"notes_ngen": [-4, 0, -3], "bass_ngen": -4},
        "name": name, "identity": name, "result": {"kind": "DocumentedUnknown", "name": name},
        "construction_choice": null});
    let mut analysis = naming.clone();
    for (key, value) in
        json!({"id": "test", "source": {"label": "bVII"}, "offset": "0", "duration": "1",
        "declared_members": [-4, 0, -3], "declared_additions": []})
        .as_object()
        .unwrap()
    {
        analysis[key] = value.clone();
    }
    json!({"schema": "melo.chord-evidence.v1", "analysis": analysis, "naming": naming,
        "interval": {"offset": "0", "duration": "1"}, "observation_status": "unavailable", "observations": []})
}

#[test]
fn exact_note_list_evidence_is_displayable() {
    assert!(
        melo_api::chord_evidence_validate(&evidence("?@TeReFa"), "?@TeReFa", None, None).is_ok()
    );
}

#[test]
fn note_list_member_and_bass_are_checked() {
    for name in ["?@TeReSo", "?@ReFaTe"] {
        assert!(melo_api::chord_evidence_validate(&evidence(name), name, None, None).is_err());
    }
}

#[test]
fn note_list_cannot_claim_a_functional_result() {
    let mut value = evidence("?@TeReFa");
    value["analysis"]["result"]["kind"] = json!("Named");
    value["naming"]["result"]["kind"] = json!("Named");
    assert!(melo_api::chord_evidence_validate(&value, "?@TeReFa", None, None).is_err());
}
