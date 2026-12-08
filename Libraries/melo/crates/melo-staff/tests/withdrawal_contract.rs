// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
use melo_staff::{StaffRequestV3, SpelledPitch};

#[test]
fn experimental_acoustic_state_is_rejected_without_reinterpreting_notes() {
    let request = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('C', 0, 4).unwrap(), 0).unwrap();
    let mut value = serde_json::to_value(&request).unwrap();
    value["reference"] = serde_json::json!({"concert-c": {"hertz": 261.6255653005986}});
    assert!(serde_json::from_value::<StaffRequestV3>(value).is_err());
    let mut value = serde_json::to_value(&request).unwrap();
    value["shared_context"] =
        serde_json::json!({"reference": "none", "collection_rotation": 0, "mode_rotation": 0});
    assert!(serde_json::from_value::<StaffRequestV3>(value).is_err());
}

#[test]
fn retained_structural_transpose_uses_the_actual_tuning_and_checks_bounds() {
    let mut request = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('C', 0, 4).unwrap(), 0).unwrap();
    let mut state=request.resolve().unwrap();
    for generator in [700.0, 696.5784284662087] {
        request.retune(generator).unwrap();
        state=request.resolve().unwrap();
        let before = state.note_sounding_pitch(1, -2, &dt_tuning::Dtf0JiMap::default()).unwrap();
        let after = state.transpose_note(1, -2, 4, 7, &dt_tuning::Dtf0JiMap::default()).unwrap();
        assert_eq!((after.nPer, after.nGen), (1, -1));
        assert!(
            (1200.0 * (after.frequency_hz / before.frequency_hz).log2() - generator).abs() < 1e-7
        );
    }
    assert!(state.transpose_note(0, 17, 4, 7, &dt_tuning::Dtf0JiMap::default()).is_err());
    assert!(state.transpose_note(1, -2, i32::MAX, i32::MIN, &dt_tuning::Dtf0JiMap::default()).is_err());
}
