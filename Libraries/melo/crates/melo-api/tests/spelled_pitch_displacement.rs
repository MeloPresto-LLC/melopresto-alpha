// SPDX-License-Identifier: Apache-2.0
//! The lattice displacement between two conventional pitch names, and the
//! pitch name at a displacement from another (owner decision 2026-11-19).
//! Neither function knows a playability limit; a pitch name is limited only
//! by what it can spell.

use serde_json::{json, Value};

fn pitch(step: &str, alter: i32, octave: i32) -> String {
    json!({"step": step, "alter": alter, "octave": octave}).to_string()
}

fn displacement(from: &str, to: &str) -> Value {
    serde_json::from_str(&melo_api::spelled_pitch_displacement_json(from, to).unwrap()).unwrap()
}

fn at_displacement(from: &str, n_per: i32, n_gen: i32) -> Value {
    serde_json::from_str(&melo_api::spelled_pitch_at_displacement_json(from, n_per, n_gen).unwrap()).unwrap()
}

#[test]
fn the_displacement_between_two_pitch_names_is_whole_periods_and_generators() {
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("G", 0, 4)), json!({"nPer": 0, "nGen": 1}));
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("D", 0, 4)), json!({"nPer": -1, "nGen": 2}));
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("C", 0, 5)), json!({"nPer": 1, "nGen": 0}));
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("C", 0, 4)), json!({"nPer": 0, "nGen": 0}));
    // C♯4 and D♭4 are two lattice points, a diesis apart, not one.
    assert_ne!(displacement(&pitch("C", 0, 4), &pitch("C", 1, 4)), displacement(&pitch("C", 0, 4), &pitch("D", -1, 4)));
}

#[test]
fn the_pitch_name_at_a_displacement_inverts_the_displacement() {
    assert_eq!(at_displacement(&pitch("C", 0, 4), 0, 1), json!({"step": "G", "alter": 0, "octave": 4}));
    assert_eq!(at_displacement(&pitch("C", 0, 4), -1, 2), json!({"step": "D", "alter": 0, "octave": 4}));
    assert_eq!(at_displacement(&pitch("D", 0, 4), 0, 0), json!({"step": "D", "alter": 0, "octave": 4}));
    let names = [("C", 0, 4), ("B", -1, 4), ("F", 1, 5), ("C", 2, 2), ("E", -2, 3), ("C", 0, 10), ("C", 0, -3)];
    for from in names {
        for to in names {
            let from = pitch(from.0, from.1, from.2);
            let to = pitch(to.0, to.1, to.2);
            let delta = displacement(&from, &to);
            let back = at_displacement(&from, delta["nPer"].as_i64().unwrap() as i32, delta["nGen"].as_i64().unwrap() as i32);
            assert_eq!(back, serde_json::from_str::<Value>(&to).unwrap(), "{from} to {to}");
        }
    }
}

#[test]
fn no_playability_limit_applies_far_outside_the_midi_range() {
    // C10 and C-3 lie outside MIDI keys 0 to 127; both are pitch names.
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("C", 0, 10)), json!({"nPer": 6, "nGen": 0}));
    assert_eq!(displacement(&pitch("C", 0, 4), &pitch("C", 0, -3)), json!({"nPer": -7, "nGen": 0}));
    assert_eq!(at_displacement(&pitch("C", 0, 4), 6, 0), json!({"step": "C", "alter": 0, "octave": 10}));
    // Eighteen generators above C is E𝄪; twenty would need three sharps,
    // which no pitch name spells.
    assert_eq!(at_displacement(&pitch("C", 0, 4), -10, 18), json!({"step": "E", "alter": 2, "octave": 4}));
}

#[test]
fn a_name_that_is_not_a_pitch_name_is_refused() {
    assert!(melo_api::spelled_pitch_displacement_json(&pitch("H", 0, 4), &pitch("C", 0, 4)).is_err());
    assert!(melo_api::spelled_pitch_displacement_json(&pitch("C", 0, 4), &pitch("C", 3, 4)).is_err());
    assert!(melo_api::spelled_pitch_displacement_json(&pitch("C", 0, 4), "\"C4\"").is_err());
    assert!(melo_api::spelled_pitch_displacement_json(&pitch("C", 0, 4), &pitch("C", 0, 2000)).is_err());
    assert!(melo_api::spelled_pitch_at_displacement_json(&pitch("C", 0, 4), 0, 20).is_err());
    assert!(melo_api::spelled_pitch_at_displacement_json(&pitch("C", 0, 4), 2000, 0).is_err());
    assert!(melo_api::spelled_pitch_at_displacement_json(&pitch("C", 0, 4), i32::MAX, i32::MIN).is_err());
}
