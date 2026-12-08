// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Chord names: `chord_name_normalize_json`, `chord_name_parse_json`,
//! `chord_name_write_json`, `chord_name_notes_json` and
//! `chord_naming_tables_json`, in several note-label packs, and
//! `chord_notes_fold_json`, with refusals; and the interval-stack functions
//! `interval_stack_triad_json` and `interval_stack_notes_json`.

use crate::report::{refusal, Report};

/// Packs that write chord names, and two that the Kernel refuses for them.
const PACKS: [&str; 4] = ["melo-canonical-solfa", "french-solfege-current", "western-letter", "jale-german"];
const REFUSED_PACKS: [&str; 3] = ["roman-stufen", "jianpu-numeric", "no-such-pack"];

fn print(r: &mut Report, id: &str, request: &str, reply: Result<String, melo_api::ApiError>) {
    r.header("chord", id);
    r.line("request", request);
    match reply {
        Ok(text) => r.line("value", &text),
        Err(error) => r.line("refused", &refusal(&error)),
    }
}

/// Records written with each pack's own labels for the mode and shape root:
/// `{mode}` and `{shape}` are replaced by the labels of the naturals named.
const RECORDS: [(&str, &str); 22] = [
    ("major_triad", r#"{"notes_nGen":[-2,2,-1],"mode":"{Do}-mode","analytical_root_nGen":-2}"#),
    ("dominant_ninth_flat", r#"{"notes_nGen":[2,6,3,0,-3],"mode":"{La}-mode","analytical_root_nGen":2,"shape_root":"{So}"}"#),
    ("hendrix", r#"{"notes_nGen":[-3,1,-2,7,-5],"mode":"{La}-mode","analytical_root_nGen":-3,"shape_root":"{Fa}"}"#),
    ("diminished_seventh_over_le", r#"{"notes_nGen":[3,0,-3,-6],"mode":"{La}-mode","analytical_root_nGen":3,"bass_nGen":-6}"#),
    ("dominant_first_inversion", r#"{"notes_nGen":[0,4,1,-2],"mode":"{Do}-mode","bass_nGen":4,"analytical_root_nGen":0,"shape_root":"{So}"}"#),
    ("unstated_shape_root", r#"{"notes_nGen":[1,5,2],"mode":"{Do}-mode","analytical_root_nGen":1}"#),
    ("missing_root", r#"{"notes_nGen":[1,5,2],"mode":"{Do}-mode"}"#),
    ("stated_out_of_scope", r#"{"notes_nGen":[1,5,2],"mode":"{Do}-mode","out_of_scope_reason":"linear-sonority"}"#),
    ("augmented_octave_tail", r#"{"notes_nGen":[-1,0,3,6],"mode":"{Do}-mode","analytical_root_nGen":-1,"shape_root":"{So}"}"#),
    ("doubly_diminished_tail", r#"{"notes_nGen":[10,-10],"mode":"{Do}-mode","analytical_root_nGen":10}"#),
    ("no_interval_name", r#"{"notes_nGen":[-17,-5],"mode":"{Do}-mode","analytical_root_nGen":-17,"bass_nGen":10}"#),
    ("root_not_sounding", r#"{"notes_nGen":[-2,2,-1],"mode":"{Do}-mode","analytical_root_nGen":5}"#),
    ("mode_unknown", r#"{"notes_nGen":[-2,2,-1],"mode":"Xx-mode","analytical_root_nGen":-2}"#),
    ("folded", r#"{"notes_nGen":[22,26,25],"mode":"{Do}-mode","analytical_root_nGen":22}"#),
    ("unstated_root_stack_of_thirds", r#"{"notes_nGen":[-2,2,-1],"mode":"{Do}-mode","bass_nGen":2}"#),
    ("unstated_root_six_four_over_dominant", r#"{"notes_nGen":[-1,-2,2],"mode":"{Do}-mode","bass_nGen":-1,"next_bass_nGen":-1,"next_application_base_nGen":-1}"#),
    ("unstated_root_augmented_sixth", r#"{"notes_nGen":[-6,-2,-5,4],"mode":"{Do}-mode","bass_nGen":-6}"#),
    ("unstated_root_bass", r#"{"notes_nGen":[-2,-3,-1],"mode":"{Do}-mode","bass_nGen":-2}"#),
    ("unstated_root_note_list_name", r#"{"notes_nGen":[0,-3,-4],"mode":"{Do}-mode","bass_nGen":0}"#),
    ("unstated_root_no_rule", r#"{"notes_nGen":[-2,-3,-1],"mode":"{Do}-mode"}"#),
    ("note_list_with_the_octave_last", r#"{"notes_nGen":[-2,5,6,9,10],"mode":"{Do}-mode","analytical_root_nGen":5,"bass_nGen":5}"#),
    ("note_list_when_no_shape_root_names", r#"{"notes_nGen":[-16,-4,-3,10,16],"mode":"{Do}-mode","analytical_root_nGen":10,"bass_nGen":10}"#),
];

fn localize(template: &str, pack: &str) -> String {
    let mut text = template.to_string();
    for (label, n_gen) in [("Do", -2), ("Re", 0), ("Mi", 2), ("Fa", -3), ("So", -1), ("La", 1), ("Ti", 3)] {
        let local = melo_api::note_class_display_label(n_gen, pack).unwrap_or_else(|_| label.to_string());
        text = text.replace(&format!("{{{label}}}"), &local);
    }
    text
}

const NAMES: [&str; 12] = [
    "Mi:So7+m9,m13",
    "Fa3+4,A6",
    "Ti:m3³/d7",
    "!Ti@Te:M3²/M6",
    "Re:So7/3",
    "Do:So5+M7/M7",
    "?@DoMuSo",
    "Mi:So7+Le",
    "Ti:m3³/Le",
    "Fu:m3³",
    "Le:Fa5+AA9",
    "Si:Ti5+dd8/3",
];

pub fn run(r: &mut Report) {
    for pack in PACKS {
        for (id, template) in RECORDS {
            let record = localize(template, pack);
            print(r, &format!("chord_name_normalize_json/{pack}/{id}"), &record, melo_api::chord_name_normalize_json(&record, pack));
        }
    }
    print(r, "chord_name_normalize_json/unreadable", "{", melo_api::chord_name_normalize_json("{", "melo-canonical-solfa"));
    print(r, "chord_name_normalize_json/not_object", "[1]", melo_api::chord_name_normalize_json("[1]", "melo-canonical-solfa"));
    for name in NAMES {
        print(r, &format!("chord_name_parse_json/{name}"), name, melo_api::chord_name_parse_json(name, "melo-canonical-solfa"));
        print(r, &format!("chord_name_notes_json/{name}"), name, melo_api::chord_name_notes_json(name, "melo-canonical-solfa"));
        if let Ok(structure) = melo_api::chord_name_parse_json(name, "melo-canonical-solfa") {
            for pack in PACKS {
                print(r, &format!("chord_name_write_json/{pack}/{name}"), &structure, melo_api::chord_name_write_json(&structure, pack));
            }
        }
    }
    for (id, structure) in [
        ("unreadable", "{"),
        ("interval_unknown", r#"{"kind":"functional","analytical_root_sounded":true,"analytical_root":null,"application_base":null,"shape":{"kind":"tertian","shape_root":-2,"numeral":5,"tail":[{"interval":"A15"}]},"bass":null}"#),
        ("base_is_shape_root", r#"{"kind":"functional","analytical_root_sounded":true,"analytical_root":null,"application_base":-2,"shape":{"kind":"tertian","shape_root":-2,"numeral":5,"tail":[]},"bass":null}"#),
    ] {
        print(r, &format!("chord_name_write_json/refused/{id}"), structure, melo_api::chord_name_write_json(structure, "melo-canonical-solfa"));
    }
    for pack in REFUSED_PACKS {
        print(r, &format!("chord_name_parse_json/refused_pack/{pack}"), "Do5", melo_api::chord_name_parse_json("Do5", pack));
        let record = RECORDS[0].1.replace("{Do}", "Do");
        print(r, &format!("chord_name_normalize_json/refused_pack/{pack}"), &record, melo_api::chord_name_normalize_json(&record, pack));
        print(r, &format!("chord_name_notes_json/refused_pack/{pack}"), "Do5", melo_api::chord_name_notes_json("Do5", pack));
        print(r, &format!("chord_naming_tables_json/refused_pack/{pack}"), pack, melo_api::chord_naming_tables_json(pack));
    }
    for pack in PACKS {
        print(r, &format!("chord_naming_tables_json/{pack}"), pack, melo_api::chord_naming_tables_json(pack));
    }
    for (id, request) in [
        ("inside", r#"{"notes_nGen":[-2,2,-1],"field":"inner"}"#),
        ("inner", r#"{"notes_nGen":[11,11,-2,-23],"field":"inner"}"#),
        ("whole", r#"{"notes_nGen":[11,-23,40],"field":"whole"}"#),
        ("unreadable", "{"),
        ("field_unknown", r#"{"notes_nGen":[1],"field":"wide"}"#),
        ("not_integers", r#"{"notes_nGen":[1.5],"field":"inner"}"#),
    ] {
        print(r, &format!("chord_notes_fold_json/{id}"), request, melo_api::chord_notes_fold_json(request));
    }
    for quality in ["major", "minor", "diminished", "augmented", "bogus"] {
        print(r, &format!("interval_stack_triad_json/{quality}"), quality, melo_api::interval_stack_triad_json(quality));
    }
    for (id, stack, n_per, n_gen) in [
        ("major_on_re", r#"["M3","m3"]"#, 0, 0),
        ("major_on_do", r#"["M3","m3"]"#, 1, -2),
        ("minor_seventh_on_la", r#"["m3","M3","m3"]"#, -1, 1),
        ("descending_fifths", r#"["-M5","-M5"]"#, 0, 0),
        ("empty_on_ti", "[]", -1, 3),
        ("leaves_the_note_classes", r#"["M3","M3"]"#, 0, 12),
        ("start_out_of_scope", r#"["M3"]"#, 0, 18),
        ("interval_unknown", r#"["M3","X9"]"#, 0, 0),
        ("unreadable", "[", 0, 0),
    ] {
        let request = format!("{stack} from ({n_per}, {n_gen})");
        print(r, &format!("interval_stack_notes_json/{id}"), &request, melo_api::interval_stack_notes_json(stack, n_per, n_gen));
    }
}
