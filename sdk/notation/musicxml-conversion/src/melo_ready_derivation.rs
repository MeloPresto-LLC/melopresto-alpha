// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The Melo-Ready derivation: a converted score's notes and staff settings
//! become one saved tonic-ambit, each staff's fitted extents, each note's
//! lattice identity and sounding pitch, and the MeloPresto-MusicXML v5
//! carriers of the timeline and the staff states.

use crate::score_time::ScoreTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One stored staff configuration and the score time it takes effect.
/// `melo-api` reads and checks the configuration itself.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigurationAt {
    at: ScoreTime,
    configuration: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Staff {
    id: String,
    number: u32,
    configurations: Vec<ConfigurationAt>,
    #[serde(default)]
    generator_trajectories: Vec<Value>,
    #[serde(default)]
    empty_span_range: Option<EmptySpanRange>,
}

/// The range of a staff's spans that have no notes, as the source score's
/// instrument states it in key numbers. A stated vocal role is its name as
/// `melo_api::melo_staff_state_v1_default_vocal_extent_json` reads it; the
/// Kernel holds the list of roles.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptySpanRange {
    low_key: i32,
    high_key: i32,
    vocal_role: Option<String>,
}

impl EmptySpanRange {
    /// The instrument's range, or none when the source states none: a
    /// MuseScore score writes the whole MIDI key range, 0 to 127, for an
    /// instrument with no range of its own.
    fn stated(&self) -> Option<(i32, i32)> {
        ((self.low_key, self.high_key) != (0, 127)).then_some((self.low_key, self.high_key))
    }
}

/// The `melo-api` code of a vocal role the Kernel does not have.
const VOCAL_ROLE_UNKNOWN: &str = "staff.vocal_role.unknown";

/// A conventional pitch name as the request gives it; `melo-api` decides
/// whether it names a pitch when it places the note.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct PitchName {
    step: char,
    alter: i32,
    octave: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    id: String,
    staff_id: String,
    at: ScoreTime,
    duration: ScoreTime,
    pitch: PitchName,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AmbitReference {
    staff_id: String,
    at: ScoreTime,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    staff_id: String,
    at: ScoreTime,
    pitch: PitchName,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    reference_timeline: Value,
    staves: Vec<Staff>,
    notes: Vec<Note>,
    melody_note_ids: Vec<String>,
    ambit_reference: AmbitReference,
    #[serde(default)]
    queries: Vec<Query>,
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

fn json_text<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

fn whole(value: &Value) -> Result<i32, String> {
    value
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or_else(|| "A lattice identity needs whole periods and generators.".to_string())
}

/// The staff request of one staff at one score time, as
/// `melo_api::melo_staff_request_with_trajectories_v3_json` assembles it from
/// the staff's configurations, the piece's timeline and its tuning curves.
fn context(staff: &Staff, reference: &Value, at: ScoreTime) -> Result<String, String> {
    Ok(melo_api::melo_staff_request_with_trajectories_v3_json(
        &json_text(&staff.configurations)?,
        &reference.to_string(),
        &json_text(&staff.generator_trajectories)?,
        &at.to_json(),
    )?)
}

/// A note's lattice identity in a state, as
/// `melo_api::melo_staff_state_v1_note_from_standard_pitch_json` gives it.
fn projection(state: &str, pitch: PitchName) -> Result<Value, String> {
    parse(&melo_api::melo_staff_state_v1_note_from_standard_pitch_json(state, pitch.step, pitch.alter, pitch.octave)?)
}

/// Derive one saved tonic-ambit, independent staff extents, each source
/// note's lattice identity and sounding pitch, and the v5 XML carriers. The
/// caller selects the melody and the staff and time that govern the
/// tonic-ambit explicitly.
///
/// Every musical fact comes from `melo-api`: the staff request at a time, a
/// note's lattice identity, sounding pitch, staff position and notehead, the
/// tonic-ambit of the melody, the extent fitted to a span's notes or the
/// default extent of an empty span, the stored settings, the tonic's note
/// class and its canonical name, the change indicator between two states, the
/// fallback pitch names of the extent's ends, the Reference Pitch identity of
/// each state (`melo_api::melo_staff_state_v1_reference_identity_json`) and
/// the XML carriers. This function checks the request's own identities, orders
/// the calls and edits a state's `extent` and `tonic_ambit` fields with the
/// answers.
pub fn melo_ready_derivation_v1_json(input: &str) -> Result<String, String> {
    let mut request: Request =
        serde_json::from_str(input).map_err(|error| format!("Invalid Melo-Ready derivation: {error}"))?;
    if request.schema != "melopresto.melo-ready-derivation.v1" {
        return Err("Unsupported Melo-Ready derivation schema".into());
    }
    let reference_xml = melo_api::melo_musicxml_reference_timeline_v5_xml(&request.reference_timeline.to_string())?;
    let mut staff_ids = BTreeSet::new();
    let mut trajectories = Vec::new();
    for staff in &request.staves {
        if staff.id.is_empty() || staff.number == 0 || !staff_ids.insert(staff.id.as_str()) {
            return Err("Missing or duplicate staff identity, or invalid staff number".into());
        }
        let state = context(staff, &request.reference_timeline, request.ambit_reference.at)?;
        // A stated vocal role is checked when the request is read, even on a
        // staff whose spans all have notes: only an unknown role refuses
        // here, and the default extent itself is derived where it is used.
        if let Some(EmptySpanRange { low_key, high_key, vocal_role: Some(role) }) = &staff.empty_span_range {
            if let Err(error) = melo_api::melo_staff_state_v1_default_vocal_extent_json(&state, *low_key, *high_key, role) {
                if error.code_text() == VOCAL_ROLE_UNKNOWN {
                    return Err(error.into());
                }
            }
        }
        // The curves as the Kernel serializes them, so that two staves are
        // compared by value and not by how their numbers were written.
        trajectories.push(parse(&state)?["generator_trajectories"].take());
    }
    if request.staves.is_empty() {
        return Err("Melo-Ready needs staff configurations".into());
    }
    if trajectories.iter().any(|curves| curves != &trajectories[0]) {
        return Err("Staves disagree on shared continuous tuning".into());
    }
    let mut notes = BTreeMap::new();
    for note in &request.notes {
        if note.id.is_empty() || notes.insert(note.id.as_str(), note).is_some() {
            return Err("Missing or duplicate note identity".into());
        }
        if !staff_ids.contains(note.staff_id.as_str()) {
            return Err("Note names an unknown staff".into());
        }
        note.at.checked_add(note.duration)?;
    }
    if request.melody_note_ids.is_empty() {
        return Err("An explicit nonempty melody is required".into());
    }
    let reference_staff = request
        .staves
        .iter()
        .find(|s| s.id == request.ambit_reference.staff_id)
        .ok_or("Ambit reference names an unknown staff")?;
    let reference_state = context(reference_staff, &request.reference_timeline, request.ambit_reference.at)?;
    melo_api::melo_staff_state_v1_validate_json(&reference_state)?;
    let mut selected = BTreeSet::new();
    let mut melody = Vec::new();
    for id in &request.melody_note_ids {
        if !selected.insert(id) {
            return Err("Duplicate melody note identity".into());
        }
        let note = notes.get(id.as_str()).ok_or("Melody names an absent source note")?;
        let point = projection(&reference_state, note.pitch)?;
        melody.push(json!({"nPer": point["nPer"], "nGen": point["nGen"]}));
    }
    let ambit = parse(&melo_api::melo_staff_state_v1_tonic_ambit_json(
        &reference_state,
        &json!({"notes": melody}).to_string(),
    )?)?;
    for index in 0..request.staves.len() {
        // Fit every span against the original complete configuration history
        // before replacing extents, so tuning history remains canonical.
        let staff = &request.staves[index];
        let mut derived = Vec::new();
        for (position, entry) in staff.configurations.iter().enumerate() {
            let end = staff.configurations.get(position + 1).map(|e| e.at);
            let state = context(staff, &request.reference_timeline, entry.at)?;
            let mut positions = Vec::new();
            for note in &request.notes {
                let note_end = note.at.checked_add(note.duration)?;
                if note.staff_id != staff.id
                    || end.is_some_and(|end| note.at >= end)
                    || (note.at < entry.at && note_end <= entry.at)
                {
                    continue;
                }
                let p = projection(&state, note.pitch)?;
                positions.push(json!({"nPer": p["nPer"], "nGen": p["nGen"]}));
            }
            let state = if !positions.is_empty() {
                melo_api::melo_staff_state_v1_fit_extent_json(&state, &json!({"notes": positions}).to_string())?
            } else if let Some(range) = &staff.empty_span_range {
                match &range.vocal_role {
                    Some(role) => melo_api::melo_staff_state_v1_default_vocal_extent_json(&state, range.low_key, range.high_key, role)?,
                    None => melo_api::melo_staff_state_v1_default_instrument_extent_json(&state, range.stated())?,
                }
            } else {
                state
            };
            let mut state = parse(&state)?;
            state["configuration"]["tonic_ambit"] = ambit.clone();
            derived.push(ConfigurationAt {
                at: entry.at,
                configuration: parse(&melo_api::melo_staff_configuration_v3_json(&state.to_string())?)?,
            });
        }
        request.staves[index].configurations = derived;
    }
    // A staff may differ in extent only. Check all change times, including times
    // when only one staff supplied a redundant configuration boundary.
    let times: BTreeSet<_> = request
        .staves
        .iter()
        .flat_map(|s| s.configurations.iter().map(|e| e.at))
        .collect();
    for at in times {
        let mut common = None;
        for staff in &request.staves {
            let state = parse(&context(staff, &request.reference_timeline, at)?)?;
            let shared = melo_api::melo_musicxml_staff_configuration_v5_xml(&state["configuration"].to_string(), None, true)?;
            if common.as_ref().is_some_and(|value| value != &shared) {
                return Err("Staves disagree on shared musical configuration".into());
            }
            common = Some(shared);
        }
    }
    let mut output_notes = Vec::new();
    for note in &request.notes {
        let staff = request
            .staves
            .iter()
            .find(|s| s.id == note.staff_id)
            .ok_or("Unknown note staff")?;
        let state = context(staff, &request.reference_timeline, note.at)?;
        let projection = projection(&state, note.pitch)?;
        let (n_per, n_gen) = (whole(&projection["nPer"])?, whole(&projection["nGen"])?);
        let sounding = parse(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&state, n_per, n_gen)?)?;
        let cents = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(&state, n_per, n_gen)?;
        let head = melo_api::melo_staff_state_v1_notehead_class(n_gen)?;
        output_notes.push(json!({"id":note.id,"projection":projection,"sounding":sounding,
            "notation":{"cents_above_extent_lower":cents,"notehead":head}}));
    }
    let mut query_ids = BTreeSet::new();
    let mut output_queries = Vec::new();
    for query in &request.queries {
        if query.id.is_empty() || !query_ids.insert(&query.id) {
            return Err("Missing or duplicate analytical query identity".into());
        }
        let staff = request
            .staves
            .iter()
            .find(|s| s.id == query.staff_id)
            .ok_or("Unknown query staff")?;
        let state = context(staff, &request.reference_timeline, query.at)?;
        let projection = projection(&state, query.pitch)?;
        let sounding = parse(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(
            &state,
            whole(&projection["nPer"])?,
            whole(&projection["nGen"])?,
        )?)?;
        output_queries.push(json!({"id":query.id,"projection":projection,"sounding":sounding}));
    }
    let mut output_staves = Vec::new();
    for staff in &request.staves {
        let mut configurations = Vec::new();
        let mut previous: Option<String> = None;
        for entry in &staff.configurations {
            let state = context(staff, &request.reference_timeline, entry.at)?;
            let tonic = parse(&melo_api::melo_staff_state_v1_tonic_pitch_label_json(&state)?)?;
            let mode_name = melo_api::canonical_note_class_name(whole(&tonic["nGen"])?)?;
            let reference_identity = parse(&melo_api::melo_staff_state_v1_reference_identity_json(&state)?)?;
            let xml = melo_api::melo_musicxml_staff_configuration_v5_xml(&entry.configuration.to_string(), Some(staff.number), false)?;
            let indicator = match &previous {
                Some(old) => parse(&melo_api::melo_staff_change_indicator_v1_json(old, &state, "melo-canonical-solfa")?)?,
                None => Value::Null,
            };
            let extent = parse(&state)?["configuration"]["extent"].take();
            let fallback = |end: &str| -> Result<Value, String> {
                parse(&melo_api::melo_staff_state_v1_fallback_pitch_json(
                    &state,
                    whole(&extent[end]["nPer"])?,
                    whole(&extent[end]["nGen"])?,
                )?)
            };
            let extent_pitches = json!({"lower": fallback("lower")?, "upper": fallback("upper")?});
            configurations.push(json!({"at":entry.at,"configuration":entry.configuration,"xml":xml,"mode_name":mode_name,
                "indicator":indicator,"extent_pitches":extent_pitches,
                "reference_identity":reference_identity}));
            previous = Some(state);
        }
        output_staves.push(json!({"id":staff.id,"number":staff.number,"configurations":configurations}));
    }
    serde_json::to_string(&json!({"schema":"melopresto.melo-ready-derived.v1",
        "tonic_ambit":ambit,"reference_xml":reference_xml,"staves":output_staves,"notes":output_notes,"queries":output_queries}))
        .map_err(|error| error.to_string())
}
