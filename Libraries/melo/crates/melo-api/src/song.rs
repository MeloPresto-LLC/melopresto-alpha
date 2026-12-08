// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use crate::error::{api_error, json_reply_unwritable, json_unreadable, ApiError, ApiErrorCode};
use crate::song_source::{SongDocumentDto, SongSourceV4};

pub fn parse_song(input: &str) -> Result<SongDocumentDto, ApiError> {
    SongSourceV4::parse(input)?.resolve()
}

/// Disposable playback projection calculated from canonical Song history.
/// This output is never a Song source record.
pub fn song_state_snapshot_json(input: &str, index: usize) -> Result<String, ApiError> {
    let song=parse_song(input)?;
    let state=song.state_map.get(index).ok_or_else(|| api_error!(SongStateIndexOutOfRange, "Song state index is out of range";
        value: index, min: 0, max: song.state_map.len() as i64 - 1))?;
    serde_json::to_string(&state.snapshot).map_err(json_reply_unwritable)
}

pub fn song_validate_json(input: &str) -> Result<String, ApiError> {
    serde_json::to_string(&SongSourceV4::parse(input)?).map_err(json_reply_unwritable)
}

/// Author one initial Song context from an explicitly spelled initial request.
/// Derived audio tuning is used to validate the performance definition, then
/// discarded; only performance controls and canonical reference/configuration
/// are returned for the document writer.
pub fn song_initial_context_json(request_json: &str, duration_us: i64) -> Result<String, ApiError> {
    let request: melo_staff::StaffRequestV3 =
        crate::error_staff::read_staff_json(request_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    let zero=melo_staff::ScoreTime::new(0,1).map_err(crate::melo_staff_error)?;
    const INITIAL: &str = "Initial Song authoring needs one explicit initial reference/configuration and a positive bounded duration";
    if request.at!=zero { return Err(api_error!(SongInitialRequestNotAtStart, INITIAL)); }
    if !request.reference_timeline.events().is_empty() {
        return Err(api_error!(SongInitialRequestHasReferenceEvents, INITIAL; count: request.reference_timeline.events().len()));
    }
    if !request.tunings.is_empty() {
        return Err(api_error!(SongInitialRequestHasTunings, INITIAL; count: request.tunings.len()));
    }
    if duration_us<=0 || duration_us>86_400_000_000 {
        return Err(api_error!(SongInitialDurationOutOfRange, INITIAL; value: duration_us, min: 1, max: 86_400_000_000_i64));
    }
    let state=request.resolve().map_err(crate::melo_staff_error)?;
    let snapshot=crate::syntonic_realtime_snapshot(crate::DtTuningDto {
        period_cents:state.period_cents,generator_cents:state.generator_cents,
        reference_tone_hz:state.reference_frequency_hz(),tone_diamond_x:0.0,tone_diamond_y:0.0
    },1,11)?;
    serde_json::to_string(&serde_json::json!({
        "format_version":4,"source_origin_us":0,"source_duration_us":duration_us,
        "reference_timeline":request.reference_timeline,
        "configuration_history":[melo_staff::StaffConfigurationAt{at:zero,configuration:request.configuration}],
        "state_map":[crate::SongSourceState{at_us:0,source_at:zero,revision:1,require_gesture:false,performance:crate::SongPerformance::from_snapshot(snapshot)}]
    })).map_err(json_reply_unwritable)
}

/// Re-author tonic-ambit from an explicitly selected melody part after edits,
/// while fitting each state's staff extent to every part that is displayed.
pub fn song_reanalyze_json(input:&str,melody_part:&str)->Result<String, ApiError> {
    let mut source=SongSourceV4::parse(input)?;
    let song=source.resolve()?;
    if !song.parts.iter().any(|part|part.id==melody_part){
        return Err(api_error!(SongMelodyPartUnknown, "Choose an existing melody analysis part"; part_id: melody_part));
    }
    for (index, state) in song.state_map.iter().enumerate() {
        let start=state.at_us;
        let end=song.state_map.get(index+1).map_or(song.duration_us,|next|next.at_us);
        let displayed:Vec<_>=song.notes.iter().filter(|note|note.onset_us<end && note.onset_us+note.duration_us>start).collect();
        let melody=melo_staff::MelodyV1{notes:displayed.iter().filter(|note|note.part_id==melody_part).map(|note|melo_staff::MelodyNoteV1{nPer:note.note.n_per,nGen:note.note.n_gen}).collect()};
        let mut effective=state.notation.resolve().map_err(crate::melo_staff_error)?;
        if !melody.notes.is_empty(){effective.tonic_ambit=Some(effective.tonic_ambit(&melody).map_err(|e| {
            let staff = crate::melo_staff_error(e);
            ApiError::new(staff.code(), staff.fields().to_vec(), format!("Melody analysis requires correction: {}", staff.message()))
        })?);}
        let positions:Vec<_>=displayed.iter().map(|note|melo_staff::LatticePositionV1{nPer:note.note.n_per,nGen:note.note.n_gen}).collect();
        if let Some(extent)=effective.fit_extent_to_notes(&positions).map_err(crate::melo_staff_error)?{effective.extent=extent;}
        let configuration=melo_staff::StaffConfigurationV3::from_effective(&effective);
        match source.configuration_history.binary_search_by_key(&state.notation.at, |entry|entry.at) {
            Ok(index)=>source.configuration_history[index].configuration=configuration,
            Err(index)=>source.configuration_history.insert(index,melo_staff::StaffConfigurationAt{at:state.notation.at,configuration}),
        }
    }
    song_validate_json(&serde_json::to_string(&source).map_err(json_reply_unwritable)?)
}

/// A faithful, independently playable excerpt. Notes crossing either boundary
/// are clipped; their identities and parts are retained. The active tempo and
/// musical state become the initial state, without resetting their revisions.
/// This is a document operation; clients own selection and practice policy.
pub fn song_excerpt_json(input: &str, start_us: i64, end_us: i64) -> Result<String, ApiError> {
    use sha2::{Digest, Sha256};
    use std::collections::BTreeSet;
    let mut song=SongSourceV4::parse(input)?;
    const EXCERPT: &str = "Excerpt must be a positive interval inside the song";
    if start_us<0 {
        return Err(api_error!(SongExcerptStartOutOfRange, EXCERPT; value: start_us, min: 0, max: song.duration_us - 1));
    }
    if end_us<=start_us { return Err(api_error!(SongExcerptEmpty, EXCERPT; start_us: start_us, end_us: end_us)); }
    if end_us>song.duration_us {
        return Err(api_error!(SongExcerptEndOutOfRange, EXCERPT; value: end_us, min: start_us + 1, max: song.duration_us));
    }
    let clip=|at:i64,duration:i64| {
        let begin=at.max(start_us);let end=(at+duration).min(end_us);
        (end>begin).then_some((begin-start_us,end-begin))
    };
    song.notes.retain_mut(|note| {
        if let Some((at,duration))=clip(note.onset_us,note.duration_us) {
            note.onset_us=at;note.duration_us=duration;true
        } else {false}
    });
    let retained:BTreeSet<_>=song.notes.iter().map(|note|note.id.clone()).collect();
    song.arrangements.retain_mut(|arrangement| {
        arrangement.event_ids.retain(|id|retained.contains(id));
        !arrangement.event_ids.is_empty()
    });
    song.sections.retain_mut(|section| {
        if let Some((at,duration))=clip(section.start_us,section.end_us-section.start_us) {
            section.start_us=at;section.end_us=at+duration;true
        } else {false}
    });
    let tempo_index=song.tempo_map.partition_point(|tempo|tempo.at_us<=start_us)-1;
    song.tempo_map.drain(..tempo_index);
    song.tempo_map.retain(|tempo|tempo.at_us<end_us);
    for tempo in &mut song.tempo_map {tempo.at_us=(tempo.at_us-start_us).max(0);}
    // Keep complete original source state/reference/tuning histories. Excerpt
    // playback is a window over them, not a fabricated absolute initial state.
    song.source_origin_us=song.source_origin_us.checked_add(start_us).ok_or_else(|| api_error!(SongExcerptOriginOverflow,
        "Excerpt source origin overflows"; source_origin_us: song.source_origin_us, start_us: start_us))?;
    song.harmony.retain_mut(|event| {
        if let Some((at,duration))=clip(event.onset_us,event.duration_us) {
            event.onset_us=at;event.duration_us=duration;true
        } else {false}
    });
    for backing in &mut song.backing {
        backing.offset_us=backing.offset_us.checked_sub(start_us).ok_or_else(|| api_error!(SongExcerptBackingOffsetOverflow,
            "Backing offset overflows at excerpt start"; offset_us: backing.offset_us, start_us: start_us))?;
    }
    song.provenance.push(melo_song::SourceRecord {
        name:song.title.clone(),sha256:format!("{:x}",Sha256::digest(input.as_bytes())),license:song.license.clone(),
        transformation:format!("MeloPresto excerpt v2; source interval [{start_us},{end_us}) microseconds; intersecting notes and harmony clipped; active tempo retained; complete source reference, configuration and performance histories preserved; all parts preserved"),
    });
    song.song_id=format!("{}:excerpt:{start_us}:{end_us}",song.song_id);
    song.duration_us=end_us-start_us;
    song_validate_json(&serde_json::to_string(&song).map_err(json_reply_unwritable)?)
}

/// Author a complete diatonic staff through existing Kernel state and analysis.
/// Conventional tonic spelling is import evidence only, never note identity.
pub fn diatonic_import_state_json(step: String, alter: i32, octave: i32, mode_rotation: u32) -> Result<String, ApiError> {
    if step.len() != 1 { return Err(tonic_step_unreadable(&step)); }
    let request = melo_staff::StaffRequestV3::standard_diatonic_for_tonic(melo_staff::SpelledPitch::new(step.chars().next().unwrap(), alter, octave).map_err(crate::melo_staff_error)?, mode_rotation).map_err(crate::melo_staff_error)?;
    serde_json::to_string(&request).map_err(json_reply_unwritable)
}

fn tonic_step_unreadable(step: &str) -> ApiError {
    api_error!(SongTonicStepUnreadable, "Expected a conventional tonic step A–G"; text: step)
}

/// Complete a diatonic notation state using the supplied melody's analysis.
pub fn diatonic_song_notation_json(
    step: String,
    alter: i32,
    octave: i32,
    mode_rotation: u32,
    notes_json: &str,
) -> Result<String, ApiError> {
    if step.len() != 1 {
        return Err(tonic_step_unreadable(&step));
    }
    let mut request = melo_staff::StaffRequestV3::standard_diatonic_for_tonic(melo_staff::SpelledPitch::new(step.chars().next().unwrap(), alter, octave).map_err(crate::melo_staff_error)?, mode_rotation).map_err(crate::melo_staff_error)?;
    let mut state=request.resolve().map_err(crate::melo_staff_error)?;
    let notes: Vec<melo_song::StructuralNote> =
        serde_json::from_str(notes_json)
            .map_err(|e| json_unreadable(ApiErrorCode::SongMelodyNotesUnreadable, &e, e.to_string()))?;
    for note in &notes {
        melo_song::StructuralNote::new(note.n_per, note.n_gen)
            .map_err(|detail| api_error!(SongStructuralNoteInvalid, detail.clone(); detail: detail))?;
    }
    let melody = melo_staff::MelodyV1 {
        notes: notes
            .iter()
            .map(|n| melo_staff::MelodyNoteV1 {
                nPer: n.n_per,
                nGen: n.n_gen,
            })
            .collect(),
    };
    state.tonic_ambit = Some(state.tonic_ambit(&melody).map_err(crate::melo_staff_error)?);
    let positions: Vec<_> = notes
        .iter()
        .map(|n| melo_staff::LatticePositionV1 {
            nPer: n.n_per,
            nGen: n.n_gen,
        })
        .collect();
    if let Some(extent) = state
        .fit_extent_to_notes(&positions)
        .map_err(crate::melo_staff_error)?
    {
        state.extent = extent;
    }
    request.configuration=melo_staff::StaffConfigurationV3::from_effective(&state);
    serde_json::to_string(&request).map_err(json_reply_unwritable)
}

/// Generate document structure from the same Serde types used by the parser.
/// Referential, temporal, tuning and musical invariants still require parse_song.
#[cfg(feature = "song-schema")]
pub fn song_schema_json() -> Result<String, ApiError> {
    let mut schema=schemars::generate::SchemaSettings::draft2020_12().into_generator().into_root_schema_for::<SongSourceV4>();
    schema.insert("title".into(),serde_json::json!("MeloPresto Song"));
    schema.insert("$id".into(),serde_json::json!("urn:melopresto:song:4"));
    schema.insert("description".into(),serde_json::json!("Generated from the canonical Rust document types. This schema validates interchange structure; the canonical melo-api parser additionally validates note identities, references, timing, arrangements and musical-state consistency."));
    schema.as_object_mut().and_then(|o|o.get_mut("properties")).and_then(|v|v.get_mut("format_version")).and_then(|v|v.as_object_mut()).ok_or_else(|| api_error!(SongSchemaFormatVersionMissing, "Schema has no format version"))?.insert("const".into(),serde_json::json!(melo_song::SONG_FORMAT_VERSION));
    serde_json::to_string_pretty(&schema).map_err(json_reply_unwritable)
}
