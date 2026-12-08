// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Conventional key regions become one Reference Pitch timeline and one
//! stored staff configuration per region.

use crate::score_time::ScoreTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PitchName {
    step: char,
    alter: i32,
    octave: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiatonicRegion {
    id: String,
    at: ScoreTime,
    tonic: PitchName,
    mode_rotation: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiatonicRegions {
    schema: String,
    reference_register_policy: String,
    generator_cents: f64,
    period_cents: f64,
    regions: Vec<DiatonicRegion>,
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

fn json_text<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

/// Interpret conventional key labels, whose nominal tonic octaves are not
/// octave-modulation evidence. The explicit ingestion policy holds the initial
/// reference register; exact spelling still supplies unbounded lattice
/// displacements. Explicitly authored lattice paths go to the Melo-Ready
/// derivation (`melo_ready_derivation_v1_json`) directly instead.
///
/// Each region's state comes from `melo_api::diatonic_import_state_json`; the
/// key change between two regions' Reference Pitches is
/// `melo_api::spelled_pitch_displacement_json`, entered into the timeline by
/// `melo_api::melo_staff_relative_key_edit_v3_json`; the stored settings are
/// validated by `melo_api::melo_staff_stored_configuration_v3_json`; the mode
/// name is the canonical name of the tonic's note class.
pub fn melo_ready_diatonic_regions_v1_json(input: &str) -> Result<String, String> {
    let request: DiatonicRegions = serde_json::from_str(input).map_err(|e| e.to_string())?;
    if request.schema != "melopresto.melo-ready-diatonic-regions.v1"
        || request.reference_register_policy != "preserve-opening-reference-octave"
    {
        return Err("Unsupported diatonic region contract or reference-register policy".into());
    }
    if !request.regions.first().is_some_and(|r| r.at == ScoreTime::ZERO) {
        return Err("Regions must start at zero".into());
    }
    let mut timeline: Option<Value> = None;
    let mut previous_pitch: Option<PitchName> = None;
    let mut previous_at: Option<ScoreTime> = None;
    let mut ids = BTreeSet::new();
    let mut regions = Vec::new();
    for region in request.regions {
        if region.id.is_empty()
            || !ids.insert(region.id.clone())
            || previous_at.is_some_and(|at| region.at <= at)
        {
            return Err("Regions require unique identities and strictly increasing times".into());
        }
        let mut context = parse(&melo_api::diatonic_import_state_json(
            region.tonic.step.to_string(),
            region.tonic.alter,
            region.tonic.octave,
            region.mode_rotation,
        )?)?;
        let mut reference: PitchName = serde_json::from_value(context["reference_timeline"]["initial"].clone())
            .map_err(|e| e.to_string())?;
        if let Some(existing) = &timeline {
            reference.octave = serde_json::from_value::<PitchName>(existing["initial"].clone())
                .map_err(|e| e.to_string())?
                .octave;
        }
        let reference_json = json_text(&reference)?;
        if let Some(previous) = previous_pitch {
            let delta = parse(&melo_api::spelled_pitch_displacement_json(&json_text(&previous)?, &reference_json)?)?;
            if delta != json!({"nPer": 0, "nGen": 0}) {
                let mut editor = context.clone();
                editor["reference_timeline"] = timeline.take().expect("a timeline follows the first region");
                timeline = Some(parse(&melo_api::melo_staff_relative_key_edit_v3_json(
                    &editor.to_string(),
                    &region.at.to_json(),
                    &delta.to_string(),
                )?)?);
            }
        } else {
            // The first region's timeline is the import state's own, whose
            // initial pitch is this reference.
            timeline = Some(context["reference_timeline"].clone());
        }
        context["configuration"]["generator_cents"] = json!(request.generator_cents);
        context["configuration"]["period_cents"] = json!(request.period_cents);
        context["initial_generator_cents"] = json!(request.generator_cents);
        context["initial_period_cents"] = json!(request.period_cents);
        context["reference_timeline"]["initial"] = serde_json::to_value(reference).map_err(|e| e.to_string())?;
        if let Some(configuration) = context["configuration"].as_object_mut() {
            configuration.remove("tonic_ambit");
        }
        let configuration = parse(&melo_api::melo_staff_stored_configuration_v3_json(&context["configuration"].to_string())?)?;
        let label = parse(&melo_api::melo_staff_state_v1_tonic_pitch_label_json(&context.to_string())?)?;
        let tonic_class = label["nGen"].as_i64().and_then(|n| i32::try_from(n).ok()).ok_or("The tonic label has no note class")?;
        regions.push(json!({"id":region.id,"at":region.at,"reference_pitch":reference,
            "configuration":configuration,"mode_name":melo_api::canonical_note_class_name(tonic_class)?}));
        previous_pitch = Some(reference);
        previous_at = Some(region.at);
    }
    serde_json::to_string(
        &json!({"schema":"melopresto.melo-ready-diatonic-regions-result.v1",
        "reference_timeline":timeline,"regions":regions}),
    )
    .map_err(|e| e.to_string())
}
