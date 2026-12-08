// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The chord-naming rules checked on every name and record the Python chord
//! tests constructed (`tests/fixtures/chord-name-cases.json`), and the tables
//! and fold those tests stated. The Python tests of the rules moved here when
//! the Python library became a client of the Kernel.
//!
//! For each name, the fixture holds the notes the earlier grammar's reader
//! found in the same chord; the notes do not depend on how a tail note or a
//! bass is spelled, so the Kernel must find the same notes in the agreed
//! spelling. For each record, the fixture holds the Kernel's result and the
//! notes of the name the earlier normalizer gave the record.

use serde_json::{json, Value};
use std::collections::BTreeSet;

const PACK: &str = "melo-canonical-solfa";

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture is readable")).expect("fixture is JSON")
}

fn labels(value: &Value) -> Vec<String> {
    value.as_array().expect("a list").iter().map(|item| item["label"].as_str().unwrap_or_else(|| item.as_str().unwrap()).to_string()).collect()
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().expect("a list").iter().map(|item| item.as_str().expect("text").to_string()).collect()
}

#[test]
fn every_name_the_python_tests_read_denotes_the_same_notes() {
    let cases = fixture("chord-name-cases.json");
    let names = cases["names"].as_array().unwrap();
    assert!(names.len() > 7900, "{}", names.len());
    let mut failures = Vec::new();
    for row in names {
        let name = row["name"].as_str().unwrap();
        let reply = melo_api::chord_name_notes_json(name, PACK);
        if let Some(code) = row.get("refused") {
            match reply {
                Err(error) if error.code_text() == code.as_str().unwrap() => {}
                other => failures.push(format!("{name}: expected the refusal {code}, got {other:?}")),
            }
            continue;
        }
        let notes: Value = match reply {
            Ok(text) => serde_json::from_str(&text).unwrap(),
            Err(error) => {
                failures.push(format!("{name}: refused {}", error.code_text()));
                continue;
            }
        };
        let found = (labels(&notes["stack"]), labels(&notes["sounding"]), notes["bass"]["label"].clone(), notes["bass_is_member"].clone());
        let expected = (texts(&row["stack"]), texts(&row["sounding"]), row["bass"].clone(), row["bass_is_member"].clone());
        if found != expected {
            failures.push(format!("{name}: {found:?} != {expected:?}"));
        }
        if let Some(round_trip) = row.get("round_trip") {
            let structure = melo_api::chord_name_parse_json(name, PACK).unwrap();
            let written: Value = serde_json::from_str(&melo_api::chord_name_write_json(&structure, PACK).unwrap()).unwrap();
            if (written["name"] == name) != round_trip.as_bool().unwrap() {
                failures.push(format!("{name}: written back as {}", written["name"]));
            }
        }
    }
    assert!(failures.is_empty(), "{} of {} names differ:\n{}", failures.len(), names.len(), failures[..failures.len().min(20)].join("\n"));
}

/// The Kernel's result for `record` agrees with `row["expect"]`, and a name
/// denotes the notes the row states.
fn check_record(row: &Value, failures: &mut Vec<String>) {
    let record = row["record"].to_string();
    let reply: Value = match melo_api::chord_name_normalize_json(&record, PACK) {
        Ok(text) => serde_json::from_str(&text).unwrap(),
        Err(error) => {
            failures.push(format!("{record}: refused {}", error.code_text()));
            return;
        }
    };
    for (key, value) in row["expect"].as_object().unwrap() {
        if &reply[key] != value {
            failures.push(format!("{record}: {key} is {}, expected {value}", reply[key]));
        }
    }
    if let (Some(name), Some(sounding)) = (reply["name"].as_str(), row.get("sounding").filter(|value| !value.is_null())) {
        let notes: Value = serde_json::from_str(&melo_api::chord_name_notes_json(name, PACK).unwrap()).unwrap();
        let found: BTreeSet<String> = labels(&notes["sounding"]).into_iter().collect();
        let expected: BTreeSet<String> = texts(sounding).into_iter().collect();
        if found != expected || notes["bass"]["label"] != row["bass"] {
            failures.push(format!("{name}: sounds {found:?} over {}, expected {expected:?} over {}", notes["bass"]["label"], row["bass"]));
        }
    }
}

#[test]
fn every_record_the_python_tests_named_gets_the_same_chord() {
    let cases = fixture("chord-name-cases.json");
    let records = cases["records"].as_array().unwrap();
    assert!(records.len() > 700, "{}", records.len());
    let mut failures = Vec::new();
    for row in records {
        check_record(row, &mut failures);
    }
    assert!(failures.is_empty(), "{} of {} records differ:\n{}", failures.len(), records.len(), failures.join("\n"));
}

#[test]
fn the_gold_set_names_its_hand_written_chords() {
    let gold = fixture("chord-name-gold.json");
    let entries = gold["entries"].as_array().unwrap();
    assert!(entries.len() >= 500);
    let ids: BTreeSet<&str> = entries.iter().map(|entry| entry["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), entries.len(), "every gold id is distinct");
    let mut families = std::collections::BTreeMap::<&str, usize>::new();
    for entry in entries {
        *families.entry(entry["family"].as_str().unwrap()).or_default() += 1;
    }
    for family in [
        "native-stack", "native-inversion", "transplant", "unstated-shape-root", "augmented-sixth", "symmetric",
        "simple-mixture", "suspension", "pedal-bass", "ingestion-fold", "worked-example",
    ] {
        assert!(families.get(family).copied().unwrap_or(0) > 0, "{family}");
    }
    assert_eq!(families["native-stack"], 42, "seven shape roots at six numerals");
    assert!(families["ingestion-fold"] >= 20);

    let mut failures = Vec::new();
    // A chord whose shape root is not stated and that several White Notes
    // could carry: a rule names it, or it takes the `?@` note-list name.
    let mut offered = BTreeSet::new();
    let mut rules = BTreeSet::new();
    for entry in entries {
        check_record(entry, &mut failures);
        // The name denotes the record's own notes, which were derived from the
        // hand-written name without the normalizer.
        if let Some(name) = entry["expect"]["name"].as_str() {
            let notes: Value = serde_json::from_str(&melo_api::chord_name_notes_json(name, PACK).unwrap()).unwrap();
            let found: BTreeSet<i64> = notes["sounding"].as_array().unwrap().iter().map(|n| n["n_gen"].as_i64().unwrap()).collect();
            let folds = entry["expect"]["folds"].as_u64().unwrap();
            let record = &entry["record"];
            let mut expected: BTreeSet<i64> = record["notes_nGen"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect();
            if let Some(bass) = record["bass_nGen"].as_i64() {
                expected.insert(bass);
            }
            if folds == 0 && found != expected {
                failures.push(format!("{}: {name} sounds {found:?}, the record holds {expected:?}", entry["id"]));
            }
        }
        if entry["expect"]["result"] == "DocumentedUnknown" {
            assert!(entry["expect"]["name"].as_str().unwrap().starts_with("?@"), "{}", entry["id"]);
            offered.insert(texts(&entry["expect"]["shape_roots"]));
        }
        if entry["family"] == "unstated-shape-root" && entry["expect"]["result"] == "Named" {
            rules.insert(entry["expect"]["shape_root_from"].as_str().unwrap().to_string());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(entries.iter().all(|entry| entry["expect"]["result"] != "Underdetermined"), "every chord is named");
    let expected_rules: BTreeSet<String> = ["fifths-above-tonic", "parallel-mode"].into_iter().map(String::from).collect();
    assert_eq!(rules, expected_rules);
    let groups: BTreeSet<Vec<String>> = [vec!["Do", "Fa", "So"], vec!["La", "Mi", "Re"], vec!["La", "Mi", "Re", "Ti"], vec!["Do", "Fa"]]
        .into_iter()
        .map(|group| group.into_iter().map(String::from).collect())
        .collect();
    assert_eq!(offered, groups);
}

#[test]
fn the_tables_hold_the_circle_of_thirds() {
    let tables: Value = serde_json::from_str(&melo_api::chord_naming_tables_json(PACK).unwrap()).unwrap();
    // The note classes in m5 order, the inner field of 21 in the middle of the 35.
    let names: Vec<&str> = tables["note_classes"].as_array().unwrap().iter().map(|n| n["label"].as_str().unwrap()).collect();
    assert_eq!(
        names.join(" "),
        "Fu Du Su Ru Lu Mu Tu Fe De Se Ra Le Me Te Fa Do So Re La Mi Ti Fi Di Si Ri Li My Ty Fy Dy Sy Ry Ly Mw Tw"
    );
    assert_eq!(tables["fields"]["inner"], json!({"min": -10, "max": 10}));
    for entry in tables["note_classes"].as_array().unwrap() {
        // Each seven steps on the generator axis is one further accidental.
        let n_gen = entry["n_gen"].as_i64().unwrap();
        let natural = entry["natural"].as_i64().unwrap();
        assert_eq!((n_gen - natural) % 7, 0);
        assert!((-3..=3).contains(&natural));
    }
    let modes: Vec<&str> = tables["modes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(modes, ["Do-mode", "Re-mode", "Mi-mode", "Fa-mode", "So-mode", "La-mode", "Ti-mode"]);
    // The canonical stacks, as section 2 of the specification prints them.
    let printed = [
        ("Do", ["M3", "m3", "M3", "m3", "m3", "M3"]),
        ("Re", ["m3", "M3", "m3", "M3", "m3", "M3"]),
        ("Mi", ["m3", "M3", "m3", "m3", "M3", "m3"]),
        ("Fa", ["M3", "m3", "M3", "m3", "M3", "m3"]),
        ("So", ["M3", "m3", "m3", "M3", "m3", "M3"]),
        ("La", ["m3", "M3", "m3", "M3", "m3", "m3"]),
        ("Ti", ["m3", "m3", "M3", "m3", "M3", "m3"]),
    ];
    let mut larger = 0;
    for (root, species) in printed {
        let entry = tables["shape_roots"].as_array().unwrap().iter().find(|r| r["label"] == root).unwrap();
        assert_eq!(texts(&entry["third_species"]), species, "{root}");
        larger += species.iter().filter(|s| **s == "M3").count();
        // Every full stack is the whole diatonic set.
        let full: BTreeSet<i64> = entry["stacks"]["13"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect();
        assert_eq!(full, (-3..=3).collect());
        assert_eq!(entry["stacks"]["1"], json!([entry["n_gen"]]));
    }
    assert_eq!(larger, 18);
    // The tail number: the smallest degree above the stack's numeral.
    let tails = tables["tail_numbers"].as_array().unwrap();
    assert_eq!(tails[0], json!({"numeral": 1, "simple_degrees": [8, 2, 3, 4, 5, 6, 7]}));
    assert_eq!(tails[3], json!({"numeral": 7, "simple_degrees": [8, 9, 10, 11, 12, 13, 14]}));
}

#[test]
fn notes_fold_by_twelve_fifths_and_are_counted() {
    let fold = |notes: &str, field: &str| -> Value {
        serde_json::from_str(&melo_api::chord_notes_fold_json(&format!(r#"{{"notes_nGen":{notes},"field":"{field}"}}"#)).unwrap()).unwrap()
    };
    for (raw, folded, folds) in [(0, 0, 0), (10, 10, 0), (-10, -10, 0), (11, -1, 1), (-11, 1, 1), (22, 10, 1), (23, -1, 2)] {
        assert_eq!(fold(&format!("[{raw}]"), "inner"), json!({"notes_nGen": [folded], "folds": folds}), "{raw}");
    }
    for raw in -40..=40 {
        let reply = fold(&format!("[{raw}]"), "inner");
        assert!((-10..=10).contains(&reply["notes_nGen"][0].as_i64().unwrap()));
        let reply = fold(&format!("[{raw}]"), "whole");
        assert!((-17..=17).contains(&reply["notes_nGen"][0].as_i64().unwrap()));
    }
    assert_eq!(fold("[0, 11, -11, 5]", "inner"), json!({"notes_nGen": [0, -1, 1, 5], "folds": 2}));
    assert_eq!(fold("[11, 11]", "inner"), json!({"notes_nGen": [-1, -1], "folds": 1}), "a note is folded once and counted once");
    assert_eq!(fold("[11, -11]", "whole"), json!({"notes_nGen": [11, -11], "folds": 0}));
}

/// The 21 distinct chord names of the converted-music store that had no name
/// in the agreed grammar until the catalogue gained the doubly augmented and
/// doubly diminished intervals: the earlier name, the record its notes make
/// (members, bass, analytical root, whether it sounds, application base and
/// shape root, nGen from Re), and the name the Kernel gives it now, which
/// sounds the earlier name's notes over its bass.
const NAMED_BY_DOUBLY_AUGMENTED_OR_DIMINISHED: [(&str, &str, &str); 21] = [
    ("Le:So7+Ly,Di/3", r#"{"notes_nGen":[-8,-6,-5,-2,0,10],"bass_nGen":-2,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"So"}"#, "Le:So7+AA9,M11/3"),
    ("Le:Fa5+Sy/5", r#"{"notes_nGen":[-6,-5,-2,10],"bass_nGen":-5,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa5+AA9/5"),
    ("Si:Ti5+Le,Tu", r#"{"notes_nGen":[-8,-3,0,3,6],"bass_nGen":6,"analytical_root_nGen":6,"analytical_root_sounded":true,"shape_root":"Ti"}"#, "Si:Ti5+d7,dd8"),
    ("!De:Fa+Si,4,Dy,My/Ti", r#"{"notes_nGen":[-3,0,3,6],"bass_nGen":3,"analytical_root_nGen":-9,"analytical_root_sounded":false,"shape_root":"Fa"}"#, "!De:Fa+A2,4,AA5,A7/A7"),
    ("Fa3+4,Dy", r#"{"notes_nGen":[-3,1,3,12],"bass_nGen":-3,"analytical_root_nGen":-3,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Fa3+4,AA5"),
    ("!Fe:Fa+Li,Di,Ri,Fy/Do", r#"{"notes_nGen":[-2,0,1,4],"bass_nGen":-2,"analytical_root_nGen":-10,"analytical_root_sounded":false,"shape_root":"Fa"}"#, "!Fe:Fa+A3,A5,A6,AA8/A5"),
    ("Si:Ti5+Le,Tu/3", r#"{"notes_nGen":[-8,-3,0,3,6],"bass_nGen":3,"analytical_root_nGen":6,"analytical_root_sounded":true,"shape_root":"Ti"}"#, "Si:Ti5+d7,dd8/3"),
    ("Te:So5+Fi,Sy", r#"{"notes_nGen":[-4,-3,0,1,10],"bass_nGen":-4,"analytical_root_nGen":-4,"analytical_root_sounded":true,"shape_root":"So"}"#, "Te:So5+M7,AA8"),
    ("Le:Fa7+Fy", r#"{"notes_nGen":[-6,-5,-2,-1,8],"bass_nGen":-6,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa7+AA8"),
    ("Si:Mi5+Ru,Mu", r#"{"notes_nGen":[-10,-8,3,6,7],"bass_nGen":6,"analytical_root_nGen":6,"analytical_root_sounded":true,"shape_root":"Mi"}"#, "Si:Mi5+dd7,dd8"),
    ("Ra:Re5+Di,Ry,11,Sy", r#"{"notes_nGen":[-10,-8,-7,-6,-2,6,7],"bass_nGen":-7,"analytical_root_nGen":-7,"analytical_root_sounded":true,"shape_root":"Re"}"#, "Ra:Re5+M7,AA8,11,A11"),
    ("My:Mi7+Mu,Ra", r#"{"notes_nGen":[-5,0,6,7,9,10],"bass_nGen":9,"analytical_root_nGen":9,"analytical_root_sounded":true,"shape_root":"Mi"}"#, "My:Mi7+dd8,d14"),
    ("Le:Fa+Sy,4,5", r#"{"notes_nGen":[-6,-5,0,10],"bass_nGen":-6,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa+AA2,4,5"),
    ("Ra:Fa3+4,Ry", r#"{"notes_nGen":[-7,-3,-1,10],"bass_nGen":-7,"analytical_root_nGen":-7,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Ra:Fa3+4,AA6"),
    ("Le:Fa5+Ri,Sy,Ty", r#"{"notes_nGen":[-6,-5,-2,4,7,10],"bass_nGen":-6,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa5+A6,AA9,A11"),
    ("Me:So5+Sy", r#"{"notes_nGen":[-5,-4,-1,9],"bass_nGen":-5,"analytical_root_nGen":-5,"analytical_root_sounded":true,"shape_root":"So"}"#, "Me:So5+AA8"),
    ("!Tu:Fa+Sy,4,Ri,My/4", r#"{"notes_nGen":[-5,-1,1,5],"bass_nGen":-5,"analytical_root_nGen":-11,"analytical_root_sounded":false,"shape_root":"Fa"}"#, "!Tu:Fa+AA2,4,A6,A7/4"),
    ("Si:Ti5+Tu,Di", r#"{"notes_nGen":[-8,0,3,6,8],"bass_nGen":6,"analytical_root_nGen":6,"analytical_root_sounded":true,"shape_root":"Ti"}"#, "Si:Ti5+dd8,M9"),
    ("Si:Ti5+Tu/3", r#"{"notes_nGen":[-8,0,3,6],"bass_nGen":3,"analytical_root_nGen":6,"analytical_root_sounded":true,"shape_root":"Ti"}"#, "Si:Ti5+dd8/3"),
    ("Le:Fa5+Sy", r#"{"notes_nGen":[-6,-5,-2,10],"bass_nGen":-6,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa5+AA9"),
    ("Le:Fa+Sy,4,Ri/4", r#"{"notes_nGen":[-6,0,4,10],"bass_nGen":0,"analytical_root_nGen":-6,"analytical_root_sounded":true,"shape_root":"Fa"}"#, "Le:Fa+AA2,4,A6/4"),
];

#[test]
fn the_store_names_that_needed_a_doubly_augmented_or_doubly_diminished_interval_are_named() {
    let mut failures = Vec::new();
    for (earlier, record, expected) in NAMED_BY_DOUBLY_AUGMENTED_OR_DIMINISHED {
        let mut record: Value = serde_json::from_str(record).unwrap();
        record["mode"] = json!("Do-mode");
        let reply: Value = match melo_api::chord_name_normalize_json(&record.to_string(), PACK) {
            Ok(text) => serde_json::from_str(&text).unwrap(),
            Err(error) => {
                failures.push(format!("{earlier}: refused {}", error.code_text()));
                continue;
            }
        };
        if reply["result"] != "Named" || reply["folds"] != 0 {
            failures.push(format!("{earlier}: {reply}"));
            continue;
        }
        let name = reply["name"].as_str().unwrap();
        if name != expected {
            failures.push(format!("{earlier}: named {name}, expected {expected}"));
        }
        let notes: Value = serde_json::from_str(&melo_api::chord_name_notes_json(name, PACK).unwrap()).unwrap();
        let found: BTreeSet<i64> = notes["sounding"].as_array().unwrap().iter().map(|n| n["n_gen"].as_i64().unwrap()).collect();
        let mut wanted: BTreeSet<i64> = record["notes_nGen"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect();
        wanted.insert(record["bass_nGen"].as_i64().unwrap());
        if found != wanted || notes["bass"]["n_gen"] != record["bass_nGen"] {
            failures.push(format!("{earlier}: {name} sounds {found:?} over {}, the earlier name {wanted:?} over {}", notes["bass"]["n_gen"], record["bass_nGen"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A tail element is refused when it names the next degree of the stack
/// (`tail_continues_stack`) or names, as an interval, a note the shape
/// root's mode supplies (`modal_tail_as_interval`).
const REFUSED_TAILS: [(&str, &str); 25] = [
    ("Do7+9", "chord.name.tail_continues_stack"),
    ("Do5+7", "chord.name.tail_continues_stack"),
    ("Do5+7,9", "chord.name.tail_continues_stack"),
    ("Do5+6,7", "chord.name.tail_continues_stack"),
    ("So7+9,13", "chord.name.tail_continues_stack"),
    ("Do3+5", "chord.name.tail_continues_stack"),
    ("Do+3", "chord.name.tail_continues_stack"),
    ("Do+3,5", "chord.name.tail_continues_stack"),
    ("Re:So7+9", "chord.name.tail_continues_stack"),
    ("Do11+13", "chord.name.tail_continues_stack"),
    ("Do5+M7", "chord.name.tail_continues_stack"),
    ("Do7+M9", "chord.name.tail_continues_stack"),
    ("Re:So5+m7", "chord.name.tail_continues_stack"),
    ("Fa5+A6,M7", "chord.name.tail_continues_stack"),
    ("Do5+M6", "chord.name.modal_tail_as_interval"),
    ("Do5+M9", "chord.name.modal_tail_as_interval"),
    ("Do3+m4", "chord.name.modal_tail_as_interval"),
    ("Do+M2", "chord.name.modal_tail_as_interval"),
    ("So5+M6", "chord.name.modal_tail_as_interval"),
    ("La5+m6", "chord.name.modal_tail_as_interval"),
    ("Re:Do5+M6", "chord.name.modal_tail_as_interval"),
    ("Do5+P8", "chord.name.modal_tail_as_interval"),
    ("Do7+M13", "chord.name.modal_tail_as_interval"),
    ("Fa5+A6,M9", "chord.name.modal_tail_as_interval"),
    ("Do5+9,M13", "chord.name.modal_tail_as_interval"),
];

/// Tails that neither continue the stack nor write a modal note as an interval.
const ACCEPTED_TAILS: [&str; 24] = [
    "Do9", "Do5+9", "Do5+9,11", "Do5+11", "So7+13", "So9+13", "Do+5", "Do+2,5", "Do+4,5", "So+4,5,7",
    "Do+5,7", "Do5+6", "Do5+m7", "La5+M6", "Mi7+M10", "Fa5+A6", "Re:So7+A12", "Do7+M11", "Le:Fa5+AA9",
    "Fa5+A6,m7", "Fa3+4,A6", "Mi:So7+m10", "Do13", "Re:So7/3",
];

#[test]
fn a_tail_neither_continues_the_stack_nor_writes_a_modal_note_as_an_interval() {
    let mut failures = Vec::new();
    for (name, code) in REFUSED_TAILS {
        match melo_api::chord_name_parse_json(name, PACK) {
            Err(error) if error.code_text() == code => {}
            other => failures.push(format!("{name}: expected the refusal {code}, got {other:?}")),
        }
    }
    for name in ACCEPTED_TAILS {
        if let Err(error) = melo_api::chord_name_parse_json(name, PACK) {
            failures.push(format!("{name}: refused {}", error.code_text()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_refusal_names_the_numeral_or_the_degree_to_write() {
    let fields = |name: &str| -> Value {
        let error = melo_api::chord_name_parse_json(name, PACK).expect_err(name);
        serde_json::from_str::<Value>(&error.to_json()).unwrap()["fields"].clone()
    };
    assert_eq!(fields("Do7+9"), json!({"degree": 9, "numeral": 9}));
    assert_eq!(fields("Do+3,5"), json!({"degree": 3, "numeral": 3}));
    assert_eq!(fields("Do5+M6"), json!({"degree": 6}));
    assert_eq!(fields("Do5+M9"), json!({"degree": 9}));
}

/// The normalizer's results for chords whose names were settled before the
/// two tail refusals: each name, read back as a record, names itself again.
#[test]
fn the_normalizer_still_names_these_chords_as_before() {
    let mut failures = Vec::new();
    for (expected, shape_root) in [
        ("Do9", Some("Do")),
        ("So9+13", Some("So")),
        ("Ti:m3³", None),
        ("Ti5+d7/3", Some("Ti")),
        ("Ti5+d7/5", Some("Ti")),
        ("Ti:m3³/d7", None),
        ("Do:M3²", None),
        ("Do3+A5/3", Some("Do")),
        ("Do:M3²/A5", None),
        ("Fa5+A6/A6", Some("Fa")),
        ("Fi:m3²", None),
        ("Ti5", Some("Ti")),
    ] {
        let notes: Value = serde_json::from_str(&melo_api::chord_name_notes_json(expected, PACK).unwrap()).unwrap();
        let sounding: Vec<i64> = notes["sounding"].as_array().unwrap().iter().map(|n| n["n_gen"].as_i64().unwrap()).collect();
        let base = notes["stack"][0]["n_gen"].as_i64().unwrap();
        let mut record = json!({
            "notes_nGen": sounding,
            "bass_nGen": notes["bass"]["n_gen"],
            "analytical_root_nGen": base,
            "mode": "Do-mode",
        });
        if let Some(root) = shape_root {
            record["shape_root"] = json!(root);
        }
        let reply: Value = serde_json::from_str(&melo_api::chord_name_normalize_json(&record.to_string(), PACK).unwrap()).unwrap();
        if reply["name"] != expected {
            failures.push(format!("{record}: {reply}, expected {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
