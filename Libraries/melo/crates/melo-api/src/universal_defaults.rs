// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The universal defaults (`KERN-009`), as an app reads them.
//!
//! The table is declared once, in the core crate `melo-defaults`. An app that
//! wants a universal default reads it here and never writes the value a second
//! time. This module translates the table and decides nothing (`KERN-003`).

use serde::Serialize;

#[derive(Serialize)]
struct ConventionalPitchNameDto {
    step: char,
    alter: i32,
    octave: i32,
}

#[derive(Serialize)]
struct UniversalDefaultsDto {
    fingertip_width_mm: f64,
    fingertip_width_min_mm: f64,
    fingertip_width_max_mm: f64,
    concert_pitch_a4_hz: f64,
    new_staff_reference_pitch: ConventionalPitchNameDto,
    new_staff_generator_cents: f64,
    new_staff_tonic_ambit: &'static str,
}

/// Every universal default, as one JSON object with one field for each entry of
/// the table in `melo-defaults`:
///
/// - `fingertip_width_mm`: the fingertip width an instrument uses until a
///   player has set their own (the fingertip rule of `KERN-006`).
/// - `fingertip_width_min_mm`, `fingertip_width_max_mm`: the narrowest and the
///   widest fingertip width an instrument can be laid out for.
/// - `concert_pitch_a4_hz`: the frequency of A4, by which a conventional pitch
///   name is given a frequency.
/// - `new_staff_reference_pitch`: the pitch Re0 sounds on a new staff, as a
///   conventional pitch name (`step`, `alter`, `octave`).
/// - `new_staff_generator_cents`: the generator of a new staff.
/// - `new_staff_tonic_ambit`: the tonic ambit of a new staff, as its serialized
///   token.
pub fn universal_defaults_json() -> String {
    let pitch = melo_defaults::NEW_STAFF_REFERENCE_PITCH;
    serde_json::to_string(&UniversalDefaultsDto {
        fingertip_width_mm: melo_defaults::FINGERTIP_WIDTH_MM,
        fingertip_width_min_mm: melo_defaults::FINGERTIP_WIDTH_MIN_MM,
        fingertip_width_max_mm: melo_defaults::FINGERTIP_WIDTH_MAX_MM,
        concert_pitch_a4_hz: melo_defaults::CONCERT_PITCH_A4_HZ,
        new_staff_reference_pitch: ConventionalPitchNameDto {
            step: pitch.step,
            alter: pitch.alter,
            octave: pitch.octave,
        },
        new_staff_generator_cents: melo_defaults::NEW_STAFF_GENERATOR_CENTS,
        new_staff_tonic_ambit: melo_defaults::NEW_STAFF_TONIC_AMBIT,
    })
    .expect("the universal defaults are finite numbers and plain text")
}
