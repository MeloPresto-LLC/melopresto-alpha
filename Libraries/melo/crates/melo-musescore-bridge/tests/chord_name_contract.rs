// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The bridge operation MeloPresto Score sends when a chord symbol is typed,
//! imported or exported (`chord_bass_suffix_validate`): the Kernel reads the
//! whole name with its one chord-name reader, in the pack
//! `melo-canonical-solfa`, and refuses a note-class label in the tail or as
//! the bass with its own sentence (`Plans/Chord_Naming_Interval_Adjuncts.md`).
use serde_json::{json, Value};
use std::ffi::{CStr, CString};

fn validate(name: &str) -> Value {
    let request = json!({"abi": 2, "op": "chord_bass_suffix_validate", "name": name});
    let text = CString::new(request.to_string()).unwrap();
    let pointer = melo_musescore_bridge::melo_musescore_bridge_request(text.as_ptr());
    let reply = unsafe { CStr::from_ptr(pointer) }.to_str().unwrap().to_string();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(pointer) };
    serde_json::from_str(&reply).unwrap()
}

fn accepted(name: &str) {
    assert_eq!(validate(name), json!({"ok": true, "result": true}), "{name}");
}

fn refused(name: &str, code: &str) {
    let reply = validate(name);
    assert_eq!(reply["ok"], false, "{name}: {reply}");
    assert_eq!(reply["code"], code, "{name}: {reply}");
}

#[test]
fn the_whole_name_is_read_in_the_agreed_grammar() {
    for name in ["Mi:So7+m9", "Ti:m3³/d7", "Re:So7/3", "Do5/3", "Do5", "Fa:Do5/5", "?@DoReSo", "Do:So5+A11/M7", "Do5/5", "Fi@Te:M3²"] {
        accepted(name);
    }
    refused("Ti:m3³/Le", "chord.name.syllable_as_bass");
    refused("Re:Fa5+Me/3", "chord.name.syllable_in_tail");
    // The bass is read first; without it the symmetric shape's tail is refused.
    refused("Fi@Te:M3²+La,Ti/Re", "chord.name.syllable_as_bass");
    refused("Fi@Te:M3²+La,Ti", "chord.name.shape_unreadable");
    refused("Re:So7/Fi", "chord.name.syllable_as_bass");
    refused("Do5/8", "chord.name.bass_unreadable");
    refused("Ti:m3³/3", "chord.name.symmetric_bass_degree");
    refused("Do5/3/5", "chord.name.slash_repeated");
    refused("Do5 /3", "chord.name.shape_unreadable");
}

#[test]
fn a_request_without_a_name_is_refused() {
    let request = json!({"abi": 2, "op": "chord_bass_suffix_validate"});
    let text = CString::new(request.to_string()).unwrap();
    let pointer = melo_musescore_bridge::melo_musescore_bridge_request(text.as_ptr());
    let reply: Value = serde_json::from_str(unsafe { CStr::from_ptr(pointer) }.to_str().unwrap()).unwrap();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(pointer) };
    assert_eq!(reply["ok"], false);
}
