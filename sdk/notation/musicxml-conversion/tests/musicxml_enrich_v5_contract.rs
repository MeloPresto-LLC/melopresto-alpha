// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

const SOURCE: &str = r#"<?xml version="1.0"?>
<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>7</divisions></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>7</duration></note>
<note><pitch><step>D</step><octave>4</octave></pitch><duration>7</duration></note></measure>
<measure number="2"><attributes><divisions>3</divisions></attributes>
<note><pitch><step>E</step><octave>4</octave></pitch><duration>3</duration></note>
<note><pitch><step>F</step><octave>4</octave></pitch><duration>3</duration></note></measure></part></score-partwise>"#;

fn timeline(generator: f64) -> Value {
    let mut config: Value =
        serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap())
            .unwrap();
    config["generator_cents"] = json!(generator);
    json!({"schema":"melo.musicxml-enrichment.v5",
        "reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},
          "events":[{"at":{"numerator":1,"denominator":4},"interval":{"nPer":-1,"nGen":3}}]},
        "states":[{"measure_index":1,"offset_divisions":0,"configuration":config}]})
}

#[test]
fn enrichment_uses_one_spelled_root_and_exact_relative_history_in_all_three_tunings() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let input = timeline(generator).to_string();
        let output = melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &input).unwrap();
        assert_eq!(
            output,
            melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &input).unwrap()
        );
        let xml = roxmltree::Document::parse(&output).unwrap();
        let nodes = |name: &str| {
            xml.descendants()
                .filter(move |node| node.tag_name().name() == name)
                .count()
        };
        assert_eq!(nodes("reference-timeline"), 1);
        assert_eq!(nodes("staff-state"), 1);
        assert_eq!(nodes("change"), 0);
        assert_eq!(nodes("reference"), 0);
        let pitches: Vec<_> = xml
            .descendants()
            .filter(|node| {
                node.tag_name().name() == "pitch" && node.tag_name().namespace().is_some()
            })
            .collect();
        assert_eq!(pitches.len(), 4);
        let state: Value = serde_json::from_str(&input).unwrap();
        let history = json!([{"at":{"numerator":0,"denominator":1},"configuration":state["states"][0]["configuration"]}]);
        for (index, pitch) in pitches.iter().enumerate() {
            let at = json!({"numerator":index,"denominator":4});
            let request = melo_api::melo_staff_request_v3_json(
                &history.to_string(),
                &state["reference_timeline"].to_string(),
                &at.to_string(),
            )
            .unwrap();
            let expected: Value = serde_json::from_str(
                &melo_api::melo_staff_state_v1_note_from_standard_pitch_json(
                    &request,
                    ['C', 'D', 'E', 'F'][index],
                    0,
                    4,
                )
                .unwrap(),
            )
            .unwrap();
            assert_eq!(
                pitch.attribute("n-per").unwrap().parse::<i32>().unwrap(),
                expected["nPer"].as_i64().unwrap() as i32
            );
            assert_eq!(
                pitch.attribute("n-gen").unwrap().parse::<i32>().unwrap(),
                expected["nGen"].as_i64().unwrap() as i32
            );
            let positions = [(1, -2), (1, -3), (0, -1), (3, -6)];
            assert_eq!(
                (
                    expected["nPer"].as_i64().unwrap(),
                    expected["nGen"].as_i64().unwrap()
                ),
                positions[index]
            );
        }
    }
}

#[test]
fn enrichment_refuses_legacy_authority_and_unsupported_cursor_positions() {
    let mut invalid = timeline(700.0);
    invalid["states"][0]["configuration"]["reference"] = json!("none");
    assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &invalid.to_string()).is_err());
    let mut invalid = timeline(700.0);
    invalid["reference_timeline"]["initial"] = json!({"key_number":62});
    assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &invalid.to_string()).is_err());
    for (n, d) in [(1, 8), (2, 1)] {
        let mut invalid = timeline(700.0);
        invalid["reference_timeline"]["events"][0]["at"] = json!({"numerator":n,"denominator":d});
        assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &invalid.to_string()).is_err());
    }
    let input = timeline(700.0).to_string();
    for tag in ["backup", "forward", "voice", "grace", "staves"] {
        let invalid = SOURCE.replace("<note>", &format!("<{tag}/><note>"));
        assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(&invalid, &input).is_err());
    }
    let output = melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &input).unwrap();
    assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(&output, &input).is_err());
}

#[test]
fn changing_divisions_preserves_exact_nonbinary_cursor_time() {
    let source = SOURCE
        .replace("<duration>7</duration>", "<duration>1</duration>")
        .replace("<duration>3</duration>", "<duration>1</duration>");
    let mut input = timeline(700.0);
    input["reference_timeline"]["events"][0]["at"] = json!({"numerator":13,"denominator":84});
    let output = melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &input.to_string()).unwrap();
    let xml = roxmltree::Document::parse(&output).unwrap();
    let positions: Vec<_> = xml
        .descendants()
        .filter(|node| node.tag_name().name() == "pitch" && node.tag_name().namespace().is_some())
        .map(|node| {
            (
                node.attribute("n-per").unwrap().parse::<i32>().unwrap(),
                node.attribute("n-gen").unwrap().parse::<i32>().unwrap(),
            )
        })
        .collect();
    assert_eq!(positions, [(1, -2), (0, 0), (-1, 2), (3, -6)]);
    let event = xml
        .descendants()
        .find(|node| node.tag_name().name() == "relative-key-change")
        .unwrap();
    assert_eq!(event.attribute("numerator"), Some("13"));
    assert_eq!(event.attribute("denominator"), Some("84"));
}

#[test]
fn source_spelling_preserves_enharmonic_identities_before_tuning_projection() {
    let root = melo_api::melo_staff_default_reference_timeline_v1_json().unwrap();
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let input = timeline(generator);
        let history = json!([{"at":{"numerator":0,"denominator":1},"configuration":input["states"][0]["configuration"]}]);
        let request = melo_api::melo_staff_request_v3_json(
            &history.to_string(),
            &root,
            r#"{"numerator":0,"denominator":1}"#,
        )
        .unwrap();
        for (step, alter, position) in [('C', 1, (-3, 5)), ('D', -1, (4, -7))] {
            let note: Value = serde_json::from_str(
                &melo_api::melo_staff_state_v1_note_from_standard_pitch_json(
                    &request, step, alter, 4,
                )
                .unwrap(),
            )
            .unwrap();
            assert_eq!(
                (
                    note["nPer"].as_i64().unwrap(),
                    note["nGen"].as_i64().unwrap()
                ),
                position
            );
        }
    }
}

fn tied_source() -> String {
    SOURCE.replace("<step>D</step>", "<step>C</step>")
        .replacen("<duration>7</duration>", "<duration>7</duration><tie type=\"start\"/>", 1)
        .replace("<duration>7</duration></note>", "<duration>7</duration><tie type=\"stop\"/></note>")
}

#[test]
fn tied_source_across_relative_key_change_retains_its_structural_spelling_and_sound() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let output = melo_musicxml_conversion::melo_musicxml_enrich_v5(&tied_source(), &timeline(generator).to_string()).unwrap();
        let xml = roxmltree::Document::parse(&output).unwrap();
        let pitches: Vec<_> = xml.descendants().filter(|node| node.has_tag_name(("urn:melopresto:musicxml:5", "pitch"))).collect();
        assert_eq!((pitches[0].attribute("n-per"), pitches[0].attribute("n-gen")), (Some("1"), Some("-2")));
        assert_eq!((pitches[1].attribute("n-per"), pitches[1].attribute("n-gen")), (Some("2"), Some("-5")));
        let before = 1200.0 - 2.0 * generator;
        let after = -1200.0 + 3.0 * generator + 2400.0 - 5.0 * generator;
        assert!((before - after).abs() < 1e-9);
        assert_eq!(xml.descendants().filter(|node| node.has_tag_name("tie")).count(), 2);
    }
}

#[test]
fn enrichment_refuses_incomplete_or_contradictory_ties_without_guessing_identity() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let input = timeline(generator);
        for source in [
            tied_source().replace("<tie type=\"start\"/>", ""),
            tied_source().replace("<tie type=\"stop\"/>", ""),
            tied_source().replace("<tie type=\"stop\"/>", "<tie type=\"stop\"/><tie type=\"stop\"/>"),
            SOURCE.replacen("<duration>7</duration>", "<duration>7</duration><tie type=\"start\"/>", 1)
                .replace("<duration>7</duration></note>", "<duration>7</duration><tie type=\"stop\"/></note>"),
        ] {
            let error = melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &input.to_string()).expect_err("unsupported tie must not be emitted as valid V5");
            assert!(error.to_lowercase().contains("tie"), "{error}");
        }
        let mut changed = input.clone();
        let mut configuration = changed["states"][0]["configuration"].clone();
        configuration["generator_cents"] = json!(generator + 1.0);
        changed["states"].as_array_mut().unwrap().push(json!({"measure_index":1,"offset_divisions":7,"configuration":configuration}));
        let error = melo_musicxml_conversion::melo_musicxml_enrich_v5(&tied_source(), &changed.to_string()).expect_err("a tuning change must not break a full tie");
        assert!(error.to_lowercase().contains("tie"), "{error}");
    }
}

#[test]
fn canonical_configuration_events_preserve_source_cursor_and_existing_attributes() {
    let mut input = timeline(700.0);
    let initial = input["states"][0]["configuration"].clone();
    let mut mode = initial.clone();
    mode["mode_rotation"] = json!(5);
    let mut collection = mode.clone();
    collection["collection_rotation"] = json!(-3);
    input["states"] = json!([
        {"measure_index":1,"offset_divisions":0,"configuration":initial},
        {"measure_index":1,"offset_divisions":7,"configuration":mode},
        {"measure_index":2,"offset_divisions":0,"configuration":collection}
    ]);
    let source = SOURCE.replace("<measure number=\"2\"><attributes><divisions>3</divisions></attributes>", "<measure number=\"2\">")
        .replace("<duration>3</duration>", "<duration>7</duration>");
    let output = melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &input.to_string()).unwrap();
    let xml = roxmltree::Document::parse(&output).unwrap();
    let measures: Vec<_> = xml.descendants().filter(|node| node.has_tag_name("measure")).collect();
    let first: Vec<_> = measures[0].children().filter(|node| node.is_element()).map(|node| node.tag_name().name()).collect();
    assert_eq!(first, ["attributes", "note", "attributes", "note"]);
    let second: Vec<_> = measures[1].children().filter(|node| node.is_element()).map(|node| node.tag_name().name()).collect();
    assert_eq!(second, ["attributes", "note", "note"]);
    assert_eq!(xml.descendants().filter(|node| node.has_tag_name(("urn:melopresto:musicxml:5", "staff-state"))).count(), 3);
    assert!(!output.contains("<melo:change>"));
    assert_eq!(output.matches("<divisions>7</divisions>").count(), 1);
    for forbidden in ["dot_stacks", "terrain", "reference-pitch", "key-number"] {
        assert!(!output.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn malformed_configuration_timelines_are_refused_by_the_canonical_enricher() {
    let valid = timeline(700.0);
    let entry = valid["states"][0].clone();
    let mut cases = Vec::new();
    for states in [json!([]), json!([entry.clone(), entry.clone()])] {
        let mut value = valid.clone();
        value["states"] = states;
        cases.push(value);
    }
    for (field, value) in [("measure_index", json!(0)), ("measure_index", json!(3)), ("offset_divisions", json!(1)), ("offset_divisions", json!(100)), ("part_id", json!("P1"))] {
        let mut value_input = valid.clone();
        value_input["states"][0][field] = value;
        cases.push(value_input);
    }
    for value in cases {
        assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, &value.to_string()).is_err(), "{value}");
    }
    for invalid in ["{", "{}", r#"{"schema":"melo.musicxml-enrichment.v4","states":[]}"#] {
        assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(SOURCE, invalid).is_err());
    }
    for namespace in ["urn:melopresto:musicxml:1", "urn:melopresto:musicxml:4", "urn:melo:musicxml:1"] {
        let source = SOURCE.replace("version=\"4.0\"", &format!("version=\"4.0\" xmlns:legacy=\"{namespace}\""));
        assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &valid.to_string()).is_err(), "{namespace}");
    }
    // The retired urn:jims:musicxml stem is an unknown namespace like any other.
    let source = SOURCE.replace("version=\"4.0\"", "version=\"4.0\" xmlns:retired=\"urn:jims:musicxml:1\"");
    assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &valid.to_string()).is_ok());
}

#[test]
fn canonical_enrichment_preserves_spelling_and_refuses_absolute_state_fields() {
    let configuration: Value = serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    let reference: Value = serde_json::from_str(&melo_api::melo_staff_default_reference_timeline_v1_json().unwrap()).unwrap();
    let musicxml = "<score-partwise><part-list><score-part id=\"P1\"><part-name>Voice</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>";
    let mut timeline = json!({"schema":"melo.musicxml-enrichment.v5","reference_timeline":reference,
        "states":[{"measure_index":1,"offset_divisions":0,"configuration":configuration}]});
    let xml = melo_musicxml_conversion::melo_musicxml_enrich_v5(musicxml, &timeline.to_string()).unwrap();
    assert_eq!(xml.matches("<melo:reference-timeline>").count(), 1);
    assert!(xml.contains("urn:melopresto:musicxml:5"));
    assert!(!xml.contains("<melo:reference>"));
    timeline["states"][0]["configuration"]["reference"] = json!("none");
    assert!(melo_musicxml_conversion::melo_musicxml_enrich_v5(musicxml, &timeline.to_string()).is_err());
}
