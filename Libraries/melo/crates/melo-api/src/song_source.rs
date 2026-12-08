// SPDX-License-Identifier: Apache-2.0
//! Canonical Song storage. Resolved performance snapshots are never serialized
//! back into the document (NAM-001, API-002).
use crate::error::{api_error, json_unreadable, ApiError, ApiErrorCode};
use crate::{DtDefinitionDto, DtSnapshotDto, DtTuningDto, TemperamentFingerprintDto};
use melo_song::*;
use melo_staff::{CheckAfterReading, ReferenceTimeline, ScoreTime, StaffConfigurationAt, StaffRequestV3};
use serde::{Deserialize, Serialize};

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongPerformance {
    pub schema_version: u16,
    pub definition: DtDefinitionDto,
    pub fingerprint: TemperamentFingerprintDto,
    pub effective_sequence: u64,
    pub tone_diamond_x: f32,
    pub tone_diamond_y: f32,
}

impl SongPerformance {
    pub(crate) fn from_snapshot(snapshot: DtSnapshotDto) -> Self {
        Self { schema_version: snapshot.schema_version, definition: snapshot.definition,
            fingerprint: snapshot.fingerprint, effective_sequence: snapshot.effective_sequence,
            tone_diamond_x: snapshot.tuning.tone_diamond_x, tone_diamond_y: snapshot.tuning.tone_diamond_y }
    }

    fn resolve(&self, request: &StaffRequestV3, revision: u64) -> Result<DtSnapshotDto, ApiError> {
        let state = request.resolve().map_err(super::melo_staff_error)?;
        crate::validate_realtime_snapshot(DtSnapshotDto {
            schema_version: self.schema_version, revision, definition: self.definition.clone(),
            fingerprint: self.fingerprint.clone(), effective_sequence: self.effective_sequence,
            tuning: DtTuningDto { period_cents: state.period_cents, generator_cents: state.generator_cents,
                reference_tone_hz: state.reference_frequency_hz(), tone_diamond_x: self.tone_diamond_x,
                tone_diamond_y: self.tone_diamond_y }
        })
    }
}

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongSourceState {
    /// Original source performance time, retained when making excerpts.
    pub at_us: i64,
    pub source_at: ScoreTime,
    pub revision: u64,
    pub require_gesture: bool,
    pub performance: SongPerformance,
}

/// The only persisted Song representation. Common content is validated through
/// the existing melo-song document validator after resolving its playback view.
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongSourceV4 {
    pub format_version: u32,
    pub song_id: String,
    pub title: String,
    pub artist: String,
    pub license: String,
    pub duration_us: i64,
    pub source_duration_us: i64,
    pub source_origin_us: i64,
    pub parts: Vec<SongPart>,
    pub notes: Vec<SongNote>,
    pub sections: Vec<SongSection>,
    pub arrangements: Vec<Arrangement>,
    pub tempo_map: Vec<TempoChange>,
    pub reference_timeline: ReferenceTimeline,
    pub configuration_history: Vec<StaffConfigurationAt>,
    pub state_map: Vec<SongSourceState>,
    pub provenance: Vec<SourceRecord>,
    #[serde(default)]
    pub harmony: Vec<HarmonicEvent>,
    #[serde(default)]
    pub backing: Vec<BackingAsset>,
}

/// Read-only disposable view for existing performance and notation consumers.
/// Deliberately no Serialize/Deserialize or mutable access to the document.
/// ```compile_fail
/// fn persist_derived(song: &melo_api::SongDocumentDto) {
///     let _ = serde_json::to_string(song);
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SongDocumentDto(pub(crate) SongDocument<DtSnapshotDto, StaffRequestV3>);

impl std::ops::Deref for SongDocumentDto {
    type Target = SongDocument<DtSnapshotDto, StaffRequestV3>;
    fn deref(&self) -> &Self::Target { &self.0 }
}

impl SongSourceV4 {
    pub(crate) fn parse(input: &str) -> Result<Self, ApiError> {
        if input.len() > MAX_SONG_BYTES {
            return Err(api_error!(SongDocumentTooLarge, "Song exceeds 32 MiB"; value: input.len(), min: 0, max: MAX_SONG_BYTES));
        }
        let source: Self = serde_json::from_str(input).map_err(|error| json_unreadable(ApiErrorCode::SongDocumentUnreadable, &error, format!("The Song is not readable JSON of a format-4 Song: {error}")))?;
        let source = source.check_after_reading()?;
        source.resolve()?;
        Ok(source)
    }

    /// The `melo-staff` values inside a Song read from JSON, checked after
    /// reading (`melo_staff::CheckAfterReading`); a refused value's code names
    /// it and its field `path` says where it sits in the Song.
    fn check_after_reading(self) -> Result<Self, ApiError> {
        use super::melo_staff_error as staff;
        let reference_timeline = self.reference_timeline.check_after_reading("reference_timeline").map_err(staff)?;
        let configuration_history =
            self.configuration_history.check_after_reading("configuration_history").map_err(staff)?;
        let mut state_map = Vec::with_capacity(self.state_map.len());
        for (index, state) in self.state_map.into_iter().enumerate() {
            let source_at = state.source_at.check_after_reading(&format!("state_map[{index}].source_at")).map_err(staff)?;
            state_map.push(SongSourceState { source_at, ..state });
        }
        Ok(Self { reference_timeline, configuration_history, state_map, ..self })
    }

    pub(crate) fn resolve(&self) -> Result<SongDocumentDto, ApiError> {
        if self.format_version != 4 {
            return Err(api_error!(SongFormatVersionUnsupported, "Expected canonical Song format 4"; value: self.format_version));
        }
        let end = self.source_origin_us.checked_add(self.duration_us).ok_or_else(|| api_error!(SongSourceWindowOverflow,
            "Song source window overflows"; source_origin_us: self.source_origin_us, duration_us: self.duration_us))?;
        const WINDOW: &str = "Song playback window must be inside its positive source duration";
        if self.source_origin_us < 0 {
            return Err(api_error!(SongSourceOriginNegative, WINDOW; value: self.source_origin_us));
        }
        if self.duration_us <= 0 { return Err(api_error!(SongDurationNotPositive, WINDOW; value: self.duration_us)); }
        if self.source_duration_us > 86_400_000_000 {
            return Err(api_error!(SongSourceDurationTooLong, WINDOW; value: self.source_duration_us, max: 86_400_000_000_i64));
        }
        if end > self.source_duration_us {
            return Err(api_error!(SongPlaybackWindowBeyondSource, WINDOW; end_us: end, source_duration_us: self.source_duration_us));
        }
        let zero = ScoreTime::new(0, 1).map_err(super::melo_staff_error)?;
        const BEGIN: &str = "The original Song performance history must begin at time zero";
        match self.state_map.first() {
            None => return Err(api_error!(SongStateMapEmpty, BEGIN)),
            Some(state) if state.at_us != 0 || state.source_at != zero => {
                return Err(api_error!(SongStateMapFirstNotAtZero, BEGIN));
            }
            Some(_) => {}
        }
        let mut previous = None;
        let mut resolved = Vec::new();
        for (index, state) in self.state_map.iter().enumerate() {
            const ORDER: &str = "Song source states need strictly increasing performance times, exact score times and revisions";
            if state.at_us < 0 || state.at_us >= self.source_duration_us {
                return Err(api_error!(SongStateTimeOutOfRange, ORDER;
                    index: index, value: state.at_us, min: 0, max: self.source_duration_us.saturating_sub(1)));
            }
            if state.revision == 0 { return Err(api_error!(SongStateRevisionZero, ORDER; index: index)); }
            if let Some((time, score_time, revision)) = previous {
                if state.at_us <= time { return Err(api_error!(SongStateTimeNotIncreasing, ORDER; index: index)); }
                if state.source_at <= score_time {
                    return Err(api_error!(SongStateScoreTimeNotIncreasing, ORDER; index: index));
                }
                if state.revision <= revision {
                    return Err(api_error!(SongStateRevisionNotIncreasing, ORDER; index: index));
                }
            }
            let request = StaffRequestV3::from_timeline(&self.configuration_history, self.reference_timeline.clone(), state.source_at).map_err(super::melo_staff_error)?;
            let effective = request.resolve().map_err(super::melo_staff_error)?;
            if effective.tonic_ambit.is_none() {
                return Err(api_error!(SongStateTonicAmbitMissing, "Song notation requires authored tonic-ambit"; index: index));
            }
            let (_, tonic_class) = effective.tonic_member().map_err(super::melo_staff_error)?;
            let mode = crate::canonical_note_class_name(tonic_class)?;
            let snapshot = state.performance.resolve(&request, state.revision)?;
            resolved.push(MusicalState { at_us: state.at_us, revision: state.revision,
                tonic: StructuralNote::from_named_octave(&mode, 0).map_err(named_note_invalid)?,
                mode, require_gesture: state.require_gesture,
                snapshot, notation: request });
            previous = Some((state.at_us, state.source_at, state.revision));
        }
        // Complete source state coverage prevents a later event from disappearing
        // at a clip boundary without a known mapping to the performance clock.
        for at in self.configuration_history.iter().map(|entry| entry.at)
            .chain(self.reference_timeline.events().iter().map(|event| event.at())) {
            if !self.state_map.iter().any(|state| state.source_at == at) {
                return Err(api_error!(SongBoundaryStateMissing,
                    "Every reference/configuration boundary needs an exact source performance state"; at: at));
            }
        }
        let active = resolved.partition_point(|state| state.at_us <= self.source_origin_us) - 1;
        resolved.drain(..active);
        resolved.retain(|state| state.at_us < end);
        for state in &mut resolved { state.at_us = (state.at_us - self.source_origin_us).max(0); }
        let document = SongDocument {
            format_version: self.format_version, song_id: self.song_id.clone(), title: self.title.clone(), artist: self.artist.clone(), license: self.license.clone(), duration_us: self.duration_us,
            parts: self.parts.clone(), notes: self.notes.clone(), sections: self.sections.clone(), arrangements: self.arrangements.clone(), tempo_map: self.tempo_map.clone(), state_map: resolved,
            provenance: self.provenance.clone(), harmony: self.harmony.clone(), backing: self.backing.clone()
        };
        document.validate().map_err(|detail| api_error!(SongDocumentInvalid, detail.clone(); detail: detail))?;
        Ok(SongDocumentDto(document))
    }
}

/// A note given by note-class name and octave that the Kernel's song crate
/// (`melo-song`) refused, with its sentence.
pub(crate) fn named_note_invalid(detail: String) -> ApiError {
    api_error!(SongNamedNoteInvalid, detail.clone(); detail: detail)
}
