// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A stock MusicXML score's key and melody become one MeloPresto staff.

use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct StockMusicxmlPitchV1 {
    step: char,
    alter: i32,
    octave: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct StockMusicxmlAnalysisV1 {
    schema: String,
    tonic: StockMusicxmlPitchV1,
    mode_rotation: u32,
    melody: Vec<StockMusicxmlPitchV1>,
    pitches: Vec<StockMusicxmlPitchV1>,
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

/// The lattice identity of each conventional pitch in the state, as
/// `melo_api::melo_staff_state_v1_note_from_standard_pitch_json` gives it.
fn projections(state: &str, pitches: &[StockMusicxmlPitchV1]) -> Result<Vec<Value>, String> {
    pitches
        .iter()
        .map(|pitch| {
            parse(&melo_api::melo_staff_state_v1_note_from_standard_pitch_json(
                state,
                pitch.step,
                pitch.alter,
                pitch.octave,
            )?)
        })
        .collect()
}

/// A melody of lattice notes, `{"notes":[{"nPer":…,"nGen":…},…]}`, the shape
/// the `melo-api` tonic-ambit and extent functions read.
fn melody(projections: &[Value]) -> Value {
    json!({"notes": projections.iter().map(|p| json!({"nPer": p["nPer"], "nGen": p["nGen"]})).collect::<Vec<_>>()})
}

/// Convert a stock score's conventional evidence (a tonic, a mode, the
/// melody's pitches and every pitch of the score) into one MeloPresto staff:
/// its Reference Pitch timeline, its stored settings with the melody's
/// tonic-ambit and the extent fitted to the score's pitches, the tonic label,
/// and each pitch's lattice identity. Every musical fact comes from
/// `melo-api`; this function only orders the calls and edits the state's
/// `extent` and `tonic_ambit` fields with the answers.
pub fn melo_stock_musicxml_analysis_v1_json(request_json: &str) -> Result<String, String> {
    let request: StockMusicxmlAnalysisV1 = serde_json::from_str(request_json)
        .map_err(|error| format!("invalid stock MusicXML analysis request: {error}"))?;
    if request.schema != "melo.stock-musicxml-analysis.v1" {
        return Err(format!(
            "unsupported stock MusicXML analysis schema {:?}",
            request.schema
        ));
    }
    let context = melo_api::diatonic_import_state_json(
        request.tonic.step.to_string(),
        request.tonic.alter,
        request.tonic.octave,
        request.mode_rotation,
    )?;
    let melody = melody(&projections(&context, &request.melody)?);
    let tonic_ambit = parse(&melo_api::melo_staff_state_v1_tonic_ambit_json(&context, &melody.to_string())?)?;
    let pitches = projections(&context, &request.pitches)?;
    let mut state = parse(&melo_api::melo_staff_state_v1_fit_extent_json(&context, &self::melody(&pitches).to_string())?)?;
    state["configuration"]["tonic_ambit"] = tonic_ambit;
    let state = state.to_string();
    let tonic = parse(&melo_api::melo_staff_state_v1_tonic_pitch_label_json(&state)?)?;
    let configuration = parse(&melo_api::melo_staff_configuration_v3_json(&state)?)?;
    let reference_timeline = parse(&context)?["reference_timeline"].take();
    serde_json::to_string(&json!({
        "schema": "melo.stock-musicxml-kernel-result.v2",
        "reference_timeline": reference_timeline,
        "configuration": configuration,
        "tonic": tonic,
        "melody": melody,
        "pitches": pitches,
    }))
    .map_err(|error| error.to_string())
}
