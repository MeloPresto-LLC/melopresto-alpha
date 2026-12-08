// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Explicit import of the existing authored version-2 song format.
use crate::error::{api_error, json_reply_unwritable, json_unreadable, ApiError, ApiErrorCode};
use crate::song_source::named_note_invalid;
use melo_song::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyNote {
    onset_ms: i64,
    duration_ms: i64,
    solfa: String,
    octave: i32,
    velocity: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyArrangement {
    notes: Vec<LegacyNote>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacySong {
    format_version: u32,
    song_id: String,
    title: String,
    artist: String,
    duration_ms: i64,
    tempo_bpm: f64,
    time_signature: [u16; 2],
    key: String,
    mode: String,
    license: String,
    difficulty_levels: BTreeMap<String, LegacyArrangement>,
}
fn micros(ms: i64) -> Result<i64, ApiError> {
    ms.checked_mul(1000)
        .ok_or_else(|| api_error!(SongV2ImportTimeOverflow, "Song time overflow"; value: ms))
}

pub fn import_v2_song_json(input: &str, source_name: &str) -> Result<String, ApiError> {
    if input.len() > MAX_SONG_BYTES {
        return Err(api_error!(SongV2ImportTooLarge, "Song exceeds import size limit";
            value: input.len(), min: 0, max: MAX_SONG_BYTES));
    }
    let legacy: LegacySong =
        serde_json::from_str(input).map_err(|e| {
            json_unreadable(ApiErrorCode::SongV2ImportUnreadable, &e, format!("Invalid version-2 song: {e}"))
        })?;
    if legacy.format_version != 2 {
        return Err(api_error!(SongV2ImportFormatVersionUnsupported,
            "The version-2 importer requires format_version 2"; value: legacy.format_version));
    }
    let mut spelling = legacy.key.chars();
    let step = spelling
        .next()
        .filter(|s| ('A'..='G').contains(s))
        .ok_or_else(|| api_error!(SongV2ImportTonicStepUnreadable,
            "Conventional tonic spelling requires review"; text: legacy.key))?;
    let accidentals: Vec<_> = spelling.collect();
    if accidentals.len() > 2
        || (!accidentals.iter().all(|c| *c == 'b') && !accidentals.iter().all(|c| *c == '#'))
    {
        return Err(api_error!(SongV2ImportTonicAccidentalUnreadable,
            "Conventional tonic accidental requires review"; text: legacy.key));
    }
    let alter = accidentals
        .iter()
        .map(|c| if *c == 'b' { -1 } else { 1 })
        .sum();
    let tonic = StructuralNote::from_named_octave(&legacy.mode, 0).map_err(named_note_invalid)?;
    let initial_tonic=melo_staff::SpelledPitch::new(step, alter, 4).map_err(crate::melo_staff_error)?;
    let mode_rotation = (0..7)
        .find(|rotation| {
            melo_staff::StaffRequestV3::standard_diatonic_for_tonic(
                initial_tonic, *rotation,
            ).ok().and_then(|request| request.resolve().ok())
            .and_then(|state| state.tonic_member().ok())
            .is_some_and(|(_, class)| class == tonic.n_gen)
        })
        .ok_or_else(|| api_error!(SongV2ImportModeNotDiatonic,
            "Legacy mode is not in the diatonic collection; review the scale"; mode: legacy.mode))?;
    let mut notes = Vec::<SongNote>::new();
    let mut unique = BTreeMap::<String, String>::new();
    let mut arrangements = Vec::new();
    for (name, source) in legacy.difficulty_levels {
        let level: Difficulty = serde_json::from_value(serde_json::Value::String(name.clone()))
            .map_err(|_| api_error!(SongV2ImportDifficultyUnknown, "Unknown legacy difficulty"; text: name))?;
        let mut event_ids = Vec::new();
        for event in source.notes {
            if event.velocity == 0 || event.velocity > 127 {
                return Err(api_error!(SongV2ImportVelocityOutOfRange, "Legacy velocity must be 1–127";
                    value: event.velocity, min: 1, max: 127));
            }
            let mut note = SongNote {
                id: String::new(),
                part_id: "instrument".into(),
                onset_us: micros(event.onset_ms)?,
                duration_us: micros(event.duration_ms)?,
                note: StructuralNote::from_named_octave(&event.solfa, event.octave).map_err(named_note_invalid)?,
                strength: f32::from(event.velocity) / 127.0,
            };
            let signature = serde_json::to_string(&note).map_err(json_reply_unwritable)?;
            let id = if let Some(id) = unique.get(&signature) {
                id.clone()
            } else {
                let id = format!("note-{}", notes.len() + 1);
                note.id = id.clone();
                notes.push(note);
                unique.insert(signature, id.clone());
                id
            };
            if event_ids.contains(&id) {
                return Err(api_error!(SongV2ImportDuplicateNote,
                    "Identical simultaneous legacy notes require duplicate-note review"; arrangement: name));
            }
            event_ids.push(id);
        }
        arrangements.push(Arrangement {
            id: name.clone(),
            name,
            level,
            event_ids,
        });
    }
    arrangements.sort_by_key(|a| a.level);
    notes.sort_by_key(|n| n.onset_us);
    let positions: Vec<_> = notes.iter().map(|n| n.note).collect();
    let request: melo_staff::StaffRequestV3 =
        serde_json::from_str(&crate::diatonic_song_notation_json(
            step.to_string(),
            alter,
            4,
            mode_rotation,
            &serde_json::to_string(&positions).map_err(json_reply_unwritable)?,
        )?)
        .map_err(|e| json_unreadable(ApiErrorCode::SongV2ImportNotationUnreadable, &e, e.to_string()))?;
    let notation=request.resolve().map_err(crate::melo_staff_error)?;
    let snapshot = crate::syntonic_realtime_snapshot(
        crate::DtTuningDto {
            period_cents: notation.period_cents,
            generator_cents: notation.generator_cents,
            reference_tone_hz: notation.reference_frequency_hz(),
            tone_diamond_x: 0.0,
            tone_diamond_y: 0.0,
        },
        1,
        11,
    )?;
    let duration_us = micros(legacy.duration_ms)?;
    let song=crate::SongSourceV4 {
        format_version:SONG_FORMAT_VERSION,song_id:legacy.song_id,title:legacy.title,artist:legacy.artist,license:legacy.license.clone(),duration_us,source_duration_us:duration_us,source_origin_us:0,
        parts:vec![SongPart{id:"instrument".into(),name:"Instrument".into(),role:PartRole::Other}],notes,
        sections:vec![SongSection{id:"complete".into(),name:"Complete song".into(),start_us:0,end_us:duration_us}],
        arrangements,
        tempo_map:vec![TempoChange{at_us:0,bpm:legacy.tempo_bpm,numerator:legacy.time_signature[0],denominator:legacy.time_signature[1]}],
        reference_timeline:request.reference_timeline,
        configuration_history:vec![melo_staff::StaffConfigurationAt{at:request.at,configuration:request.configuration}],
        state_map:vec![crate::SongSourceState{at_us:0,source_at:request.at,revision:1,require_gesture:false,performance:crate::SongPerformance::from_snapshot(snapshot)}],
        provenance:vec![SourceRecord{name:source_name.into(),sha256:format!("{:x}",Sha256::digest(input.as_bytes())),license:legacy.license,transformation:"Explicit MeloPresto version-2 import; authored notes and arrangements retained; whole-song section; part role unspecified in source".into()}],
        harmony:vec![],backing:vec![],
    };
    crate::song_validate_json(&serde_json::to_string(&song).map_err(json_reply_unwritable)?)
}
