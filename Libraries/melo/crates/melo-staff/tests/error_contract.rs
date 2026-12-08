// SPDX-License-Identifier: MPL-2.0
//! A `melo-staff` refusal is a typed reason carrying the values that differ
//! from case to case; its `Display` writes the sentence for logs.

use melo_staff::*;

#[test]
fn an_unreadable_interval_carries_its_text_and_writes_the_sentence() {
    let error = parse_relative_interval(" bogus ").unwrap_err();
    assert_eq!(
        error,
        MeloStaffError::Reference(ReferenceError::IntervalUnreadable { text: "bogus".into() })
    );
    assert_eq!(
        error.to_string(),
        "Enter an interval such as M6, -M6, or P8 + M6. Use integer multipliers for other intervals."
    );
}

#[test]
fn a_typed_error_with_no_sentence_of_its_own_writes_a_plain_sentence() {
    assert_eq!(
        notehead_class_for_nGen(18).unwrap_err().to_string(),
        "nGen = 18 is outside MeloPresto scope [-17, +17]"
    );
    assert_eq!(
        MeloStaffError::PeriodNot1200 { period_cents: 1201.0 }.to_string(),
        "The period must be 1200 cents, not 1201."
    );
}

/// A well-shaped request read from JSON, with one value replaced.
fn request_with(pointer: &str, value: serde_json::Value) -> String {
    let request = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('C', 0, 4).unwrap(), 0).unwrap();
    let mut json = serde_json::to_value(&request).unwrap();
    *json.pointer_mut(pointer).unwrap() = value;
    json.to_string()
}

fn in_document(path: &str, error: MeloStaffError) -> MeloStaffError {
    MeloStaffError::InDocument { path: path.into(), error: Box::new(error) }
}

#[test]
fn reading_checks_the_shape_and_the_check_after_reading_names_the_refused_value_and_where_it_sits() {
    // A pitch letter no pitch name has: the shape is right, so reading succeeds.
    let text = request_with("/reference_timeline/initial/step", "H".into());
    let request: StaffRequestV3 = serde_json::from_str(&text).unwrap();
    let error = request.check_after_reading("").unwrap_err();
    assert_eq!(
        error,
        in_document(
            "reference_timeline.initial",
            MeloStaffError::Reference(ReferenceError::PitchSpelling { step: 'H', alter: 0 })
        )
    );
    assert_eq!(error.to_string(), "Use a pitch letter A–G with at most a double accidental.");

    let text = request_with("/at/denominator", 0.into());
    let request: StaffRequestV3 = serde_json::from_str(&text).unwrap();
    assert_eq!(
        request.check_after_reading("").unwrap_err(),
        in_document("at", MeloStaffError::Reference(ReferenceError::ScoreTimeInvalid { numerator: 0, denominator: 0 }))
    );

    let at = ScoreTime::new(1, 1).unwrap();
    let event = serde_json::json!([{"at": at, "interval": {"nPer": 0, "nGen": 0}}]);
    let text = request_with("/reference_timeline/events", event);
    let request: StaffRequestV3 = serde_json::from_str(&text).unwrap();
    assert_eq!(
        request.check_after_reading("").unwrap_err(),
        in_document("reference_timeline.events[0]", MeloStaffError::Reference(ReferenceError::KeyChangeZero { at }))
    );

    // A score time is normalized by the check, as reading normalized it.
    let time: ScoreTime = serde_json::from_str(r#"{"numerator":2,"denominator":4}"#).unwrap();
    assert_eq!(time.check_after_reading("").unwrap(), ScoreTime::new(1, 2).unwrap());

    // JSON of the wrong shape is still refused by reading.
    assert!(serde_json::from_str::<StaffRequestV3>(&request_with("/at/denominator", (-1).into())).is_err());
}
