// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! How `melo-api` gives codes to the refusals of the theory crates
//! (`melo-note-class`, `melo-note`, `melo-octave`, `melo-scale`), the note-label
//! packs (`melo-notation-labels`) and the isotone lanes of `dt-geometry`.

use crate::error::{api_error, ApiError};
use melo_note_class::{OutOfScope, MAX_NGEN, MIN_NGEN};

impl From<OutOfScope> for ApiError {
    fn from(error: OutOfScope) -> Self {
        api_error!(TheoryNoteClassOutOfScope, error.to_string();
            value: error.nGen, min: MIN_NGEN, max: MAX_NGEN)
    }
}

impl From<melo_scale::ScaleError> for ApiError {
    fn from(error: melo_scale::ScaleError) -> Self {
        use melo_scale::ScaleError as E;
        let message = error.to_string();
        match error {
            E::Empty => api_error!(TheoryScaleEmpty, message),
            E::DegenerateStep { index } => api_error!(TheoryScaleStepUnison, message; index: index),
            E::DoesNotClose { sum } => api_error!(TheoryScaleNotClosed, message; n_per: sum.nPer, n_gen: sum.nGen),
            E::UnknownInterval { label } => api_error!(TheoryIntervalLabelUnknown, message; text: label),
            E::OutOfScope { nGen } => OutOfScope { nGen }.into(),
        }
    }
}

impl From<melo_notation_labels::NoteLabelError> for ApiError {
    fn from(error: melo_notation_labels::NoteLabelError) -> Self {
        use melo_notation_labels::NoteLabelError as E;
        let message = error.to_string();
        match error {
            E::UnknownPack(id) => api_error!(LabelsPackUnknown, message; pack_id: id),
            E::InvalidPack { id, reason: _ } => api_error!(LabelsPackInvalid, message; pack_id: id),
            E::InvalidJson { id, reason: _ } => api_error!(LabelsPackUnreadable, message; pack_id: id),
            E::MissingLabel { id, name } => {
                api_error!(LabelsLabelMissing, message; pack_id: id, name: name.as_str())
            }
        }
    }
}

/// The octave number of the note at (`n_per`, `n_gen`) has no `i32` value.
pub(crate) fn octave_number_overflow(n_per: i32, n_gen: i32) -> ApiError {
    api_error!(TheoryOctaveNumberOverflow, format!("octave number of ({n_per}, {n_gen}) leaves i32 range");
        n_per: n_per, n_gen: n_gen)
}

/// The note of a note class in an octave has no `i32` period count.
pub(crate) fn note_octave_overflow(n_gen: i32, octave: i32) -> ApiError {
    api_error!(TheoryNoteOctaveOverflow,
        format!("the note of note class nGen = {n_gen} in octave {octave} leaves i32 range");
        n_gen: n_gen, octave: octave)
}

/// A refusal of `dt-geometry`'s isotone lane definition, with the values it
/// judged: from a staff's MOS embedding through `melo-staff`. `message` is the caller's sentence for logs.
pub(crate) fn isotone_lane_error(error: dt_geometry::IsotoneLaneError, message: String) -> ApiError {
    use dt_geometry::IsotoneLaneError as E;
    match error {
        E::ZeroScaleStepCount { large_steps, small_steps } => api_error!(LayoutIsotoneLaneStepCountZero, message;
            large_steps: large_steps, small_steps: small_steps),
        E::NonCoprimeScaleStepCounts { large_steps, small_steps } => {
            api_error!(LayoutIsotoneLaneStepCountsNotCoprime, message;
                large_steps: large_steps, small_steps: small_steps)
        }
        E::InvalidPeriod { period_cents } => api_error!(LayoutIsotoneLanePeriodInvalid, message; value: period_cents),
        E::InvalidGenerator { generator_cents } => {
            api_error!(LayoutIsotoneLaneGeneratorNotFinite, message; value: generator_cents)
        }
        E::InvalidCoincidenceEpsilon { coincidence_epsilon } => {
            api_error!(LayoutIsotoneLaneCoincidenceEpsilonInvalid, message; value: coincidence_epsilon)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    use serde_json::{json, Value};

    fn refused<T: std::fmt::Debug>(result: Result<T, ApiError>, code: &str) -> ApiError {
        let error = result.expect_err("a refusal");
        assert_eq!(error.code_text(), code, "{}", error.message());
        error
    }

    #[test]
    fn note_classes_octaves_and_labels_refuse_with_codes() {
        let error = refused(canonical_note_class_name(18), "theory.note_class.out_of_scope");
        assert_eq!(error.message(), "nGen = 18 is outside MeloPresto scope [-17, +17]");
        assert_eq!(error.field("value"), Some(&json!(18)));
        assert_eq!(error.field("min"), Some(&json!(-17)));
        assert_eq!(error.field("max"), Some(&json!(17)));
        let error = refused(note_for_lattice_json(0, -18), "theory.note_class.out_of_scope");
        assert_eq!(error.message(), "nGen = -18 is outside MeloPresto scope [-17, +17]");
        let error = refused(note_transpose_json(0, 17, 0, 1), "theory.note_class.out_of_scope");
        assert_eq!(error.field("value"), Some(&json!(18)));
        let error = refused(octave_number(i32::MIN, -2), "theory.octave_number.overflow");
        assert_eq!(error.field("n_per"), Some(&json!(i32::MIN)));
        assert_eq!(error.message(), format!("octave number of ({}, -2) leaves i32 range", i32::MIN));
        refused(note_name_display_label(i32::MIN, -2, "western-letter"), "theory.octave_number.overflow");
        let error = refused(note_for_class_octave_json(17, i32::MIN), "theory.note.octave_overflow");
        assert_eq!(error.field("octave"), Some(&json!(i32::MIN)));
        let error = refused(note_class_display_label(0, "missing"), "labels.pack.unknown");
        assert_eq!(error.field("pack_id"), Some(&json!("missing")));
        assert_eq!(error.message(), "unknown note-label pack: missing");
        refused(note_name_display_label(0, 0, "missing"), "labels.pack.unknown");
    }

    #[test]
    fn intervals_scales_and_stacks_refuse_with_codes() {
        let error = refused(interval_for_label_json("X9"), "theory.interval_label.unknown");
        assert_eq!(error.field("text"), Some(&json!("X9")));
        let error = refused(scale_from_interval_labels_json(r#"["M2","X9"]"#), "theory.interval_label.unknown");
        assert_eq!(error.message(), "unknown interval label: X9");
        refused(scale_from_interval_labels_json("[]"), "theory.scale.empty");
        let error = refused(scale_from_interval_labels_json(r#"["M2"]"#), "theory.scale.not_closed");
        assert_eq!(error.field("n_per"), Some(&json!(-1)));
        refused(scale_from_interval_labels_json("{"), "theory.interval_labels_json.unreadable");
        let error = refused(interval_stack_triad_json("bogus"), "theory.triad_quality.unknown");
        assert_eq!(error.field("text"), Some(&json!("bogus")));
        assert_eq!(error.message(), "unknown triad quality: bogus");
        refused(interval_stack_notes_json(r#"["M3"]"#, 0, 18), "theory.note_class.out_of_scope");
        let error = refused(interval_stack_notes_json(r#"["M3"]"#, 0, 15), "theory.note_class.out_of_scope");
        assert_eq!(error.field("value"), Some(&json!(19)));
        let error = refused(interval_stack_notes_json(r#"["M3","X9"]"#, 0, 0), "theory.interval_label.unknown");
        assert_eq!(error.field("text"), Some(&json!("X9")));
        refused(interval_stack_notes_json("[", 0, 0), "theory.interval_stack_json.unreadable");
        refused(interval_stack_notes_json(r#"{"root":{"nPer":0,"nGen":0}}"#, 0, 0), "theory.interval_stack_json.unreadable");
    }

    #[test]
    fn isotone_lanes_and_hex_fields_refuse_with_codes() {
        let spec = |kind: &str, size_x: f64, range: Value| {
            serde_json::from_value::<HexFieldSpecDto>(json!({
                "field": {"center_spacing": {"x": 1.0, "y": 1.0}, "row_offset": 0.5,
                    "button_shape": {"kind": kind, "size": {"x": size_x, "y": 1.0}}},
                "projection": {"kind": "layout"},
                "range": range,
            }))
            .unwrap()
        };
        let range = json!({"min_row": 0, "max_row": 1, "min_column": 0, "max_column": 1});
        let error = refused(hex_field_cells(spec("Whobawi", 1.0, range.clone())), "layout.hex_field.shape_unsupported");
        assert_eq!(error.field("shape"), Some(&json!("Whobawi")));
        refused(hex_field_cells(spec("Circle", 1.0, range.clone())), "layout.hex_field.shape_unsupported");
        let error = refused(hex_field_cells(spec("Hexagon", 0.0, range.clone())), "layout.hex_field_value.not_positive");
        assert_eq!(error.field("path"), Some(&json!("field.button_shape.size.x")));
        assert_eq!(error.message(), "field.button_shape.size.x must be finite and greater than zero");
        let inverted = json!({"min_row": 1, "max_row": 0, "min_column": 0, "max_column": 1});
        refused(hex_field_cells(spec("Hexagon", 1.0, inverted)), "layout.hex_field_range.rows_empty");
        let wide = json!({"min_row": 0, "max_row": 1, "min_column": 0, "max_column": 5000});
        let error = refused(hex_field_hit_test(spec("Hexagon", 1.0, wide), 0.0, 0.0), "layout.hex_field_range.too_many_columns");
        assert_eq!(error.field("value"), Some(&json!(5001)));
        let far = json!({"min_row": 70000, "max_row": 70001, "min_column": 0, "max_column": 1});
        let error = refused(hex_field_cells(spec("Hexagon", 1.0, far)), "layout.layout_position.out_of_range");
        assert_eq!(error.field("name"), Some(&json!("range.min_row")));
        let error = refused(wicki_layout_lattice_point(i32::MAX, 0), "layout.layout_position.out_of_range");
        assert_eq!(error.field("name"), Some(&json!("row")));
        refused(hex_field_cells_json("{"), "layout.hex_field_spec.unreadable");
    }

    #[test]
    fn songs_refuse_with_codes() {
        refused(parse_song("{"), "song.document.unreadable");
        let source = import_v2_song_json(include_str!("../tests/fixtures/song-v2/CMajor_Scale_Drill.melosong"), "scale").unwrap();
        let error = refused(song_excerpt_json(&source, -1, 1000), "song.excerpt_start.out_of_range");
        assert_eq!(error.message(), "Excerpt must be a positive interval inside the song");
        refused(song_excerpt_json(&source, 1000, 1000), "song.excerpt.empty");
        refused(song_state_snapshot_json(&source, 9), "song.state_index.out_of_range");
        refused(song_reanalyze_json(&source, "nobody"), "song.melody_part.unknown");
        refused(diatonic_import_state_json("CD".into(), 0, 4, 0), "song.tonic_step.unreadable");
        let mut wrong: Value = serde_json::from_str(&source).unwrap();
        wrong["format_version"] = json!(3);
        refused(song_validate_json(&wrong.to_string()), "song.format_version.unsupported");
        let mut v2: Value = serde_json::from_str(include_str!("../tests/fixtures/song-v2/CMajor_Scale_Drill.melosong")).unwrap();
        v2["format_version"] = json!(3);
        refused(import_v2_song_json(&v2.to_string(), "bad"), "song.v2_import.format_version_unsupported");
        v2["format_version"] = json!(2);
        v2["mode"] = json!("Xx");
        let error = refused(import_v2_song_json(&v2.to_string(), "bad"), "song.named_note.invalid");
        assert!(error.field("detail").is_some());
        refused(import_v2_song_json("[", "bad"), "song.v2_import.unreadable");
    }

    #[test]
    fn musicxml_staff_state_refuses_with_codes() {
        refused(melo_musicxml_reference_timeline_v5_json("<x"), "musicxml.document.unreadable");
        let error = refused(melo_musicxml_reference_timeline_v5_json("<x/>"), "musicxml.element.unexpected");
        assert_eq!(error.field("expected"), Some(&json!("reference-timeline")));
        let ns = "xmlns:melo=\"urn:melopresto:musicxml:5\"";
        let missing = format!("<melo:reference-timeline {ns}><melo:initial-pitch step=\"D\" alter=\"0\"/></melo:reference-timeline>");
        let error = refused(melo_musicxml_reference_timeline_v5_json(&missing), "musicxml.attribute.missing");
        assert_eq!(error.field("attribute"), Some(&json!("octave")));
        let number = format!("<melo:staff-state number=\"0\" {ns}/>");
        refused(melo_musicxml_staff_configuration_v5_json(&number), "musicxml.staff_number.out_of_range");
        let child = format!("<melo:staff-state {ns}><melo:bogus/></melo:staff-state>");
        refused(melo_musicxml_staff_configuration_v5_json(&child), "musicxml.staff_child.unexpected");
        refused(melo_musicxml_staff_configuration_v5_xml("{", None, false), "musicxml.staff_configuration_json.unreadable");
        refused(melo_musicxml_reference_timeline_v5_xml("{"), "musicxml.reference_timeline_json.unreadable");
    }

    #[test]
    fn chord_evidence_and_bass_suffixes_refuse_with_codes() {
        let evidence: Value = serde_json::from_str(include_str!("../tests/fixtures/chord-evidence.json")).unwrap();
        let name = evidence["naming"]["name"].as_str().unwrap().to_string();
        let mut broken = evidence.clone();
        broken["interval"]["duration"] = json!("1/0");
        let error = refused(chord_evidence_validate(&broken, &name, None, None), "chord.time_denominator.out_of_range");
        assert_eq!(error.field("value"), Some(&json!(0)));
        broken["interval"]["duration"] = json!("x");
        refused(chord_evidence_validate(&broken, &name, None, None), "chord.time_numerator.unreadable");
        let mut broken = evidence.clone();
        broken["schema"] = json!("other");
        refused(chord_evidence_validate(&broken, &name, None, None), "chord.evidence.schema_unknown");
        refused(chord_evidence_validate(&evidence, "Re5", None, None), "chord.naming.name_differs");
        refused(chord_evidence_validate(&json!(1), &name, None, None), "chord.evidence.unreadable");
    }
}
