// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The tuning state MeloPresto Jammer states, and the records of its notes.
//!
//! The engine holds no sound production. Every tuning state, every key
//! change, every Blue Axis bend and every note record comes from the stated
//! tuning state held here and the Kernel's stateless functions
//! (`melo_api::note_start_event`, `melo_api::transposed_reference_pitch`;
//! `KERN-017`). The synthesizer that sounds the notes is another process's;
//! it is sent these records. This crate's tests hold each fact stated here
//! to the Kernel's sound-production component, which MeloPresto Synth is
//! built on, so that the records and the sound agree.
//!
//! Threads. The control thread (the app's thread that prepares a stated
//! state or starts the output stream) makes the whole holder: the stated
//! state with its temperament definition, the temperament's data, read once,
//! and the prepared tuning choices, each checked. That is the only place
//! that asks for memory. The holder then moves into the audio core, which
//! the output stream's callback owns; from there on the callback is its only
//! reader and its only writer. It reads the state by reference for every
//! record, and at a key change or a choice of prepared tuning it writes the
//! state's five tuning numbers and its revision in place, in the queue's
//! order with the notes. Those are plain numbers: the callback takes no
//! lock, asks for no memory and waits for nothing (`RT-001`). The change of
//! tuning is made on the callback, not handed over from the control thread,
//! because it must fall between the same notes as the command that asked
//! for it, and because a command that all notes off discards must change
//! nothing.

// Some of what is here is read only by the Android entry points or the debug bridge.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use crate::sound_library::JammerLibrary;
use melo_api::{DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, TemperamentData};

/// The name of the MeloPresto Sound whose tuning free play starts in: the
/// sound MeloPresto Synth starts on. The app's own choice; the Kernel has no
/// default sound.
pub(crate) const DEFAULT_SOUND_NAME: &str = "Pipes";

/// How many notes MeloPresto Synth sounds at once: the voices of the
/// Kernel's sound-production component, which the plug-in is built on. Kept
/// for the tests alone, as what they expect of MeloPresto Synth: the engine
/// itself takes each synthesizer's count from its receiver profile
/// (`hosted_synth::JammerHostedSynth::voice_count`), 16 for MeloPresto Synth
/// and 32 for MeloPresto Singer, and applies no limit for a synthesizer whose
/// profile states none.
#[cfg(test)]
pub(crate) const MELOPRESTO_SYNTH_VOICES: usize = 16;

/// What the Kernel's live-parameter table states about a tuning: the range
/// of each number a MeloPresto Sound accepts, and the code of each prime
/// limit. Read once, on the control thread.
struct TuningLimits {
    generator_cents: (f32, f32),
    period_cents: (f32, f32),
    reference_tone_hz: (f32, f32),
    prime_limit_codes: Vec<(u8, f32)>,
}

fn tuning_limits() -> Result<&'static TuningLimits, String> {
    static LIMITS: std::sync::OnceLock<Result<TuningLimits, String>> = std::sync::OnceLock::new();
    LIMITS
        .get_or_init(|| {
            let rows: Vec<serde_json::Value> =
                serde_json::from_str(&melo_api::live_param_schema_json()?).map_err(|error| error.to_string())?;
            let row = |id: &str| {
                rows.iter().find(|row| row["id"] == id).ok_or_else(|| format!("the live-parameter table has no {id}"))
            };
            let range = |id: &str| -> Result<(f32, f32), String> {
                let row = row(id)?;
                match (row["min"].as_f64(), row["max"].as_f64()) {
                    (Some(min), Some(max)) => Ok((min as f32, max as f32)),
                    _ => Err(format!("the live-parameter table states no range for {id}")),
                }
            };
            let prime_limit_codes = row("tuning.prime_limit")?["values"]
                .as_array()
                .ok_or("the live-parameter table lists no prime limits")?
                .iter()
                .map(|value| match (value["prime_limit"].as_u64(), value["value"].as_f64()) {
                    (Some(limit), Some(code)) => Ok((limit as u8, code as f32)),
                    _ => Err(format!("an unreadable prime limit {value}")),
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(TuningLimits {
                generator_cents: range("tuning.generator_cents")?,
                period_cents: range("tuning.period_cents")?,
                reference_tone_hz: range("tuning.reference_tone")?,
                prime_limit_codes,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// `tuning` as MeloPresto Synth holds it: the period, the generator and the
/// Reference Pitch as binary32 numbers (the projection
/// `melo_api::verify_prepared_realtime_snapshot` accepts), each within the
/// range a MeloPresto Sound accepts. A tuning outside a range is refused, as
/// the Kernel's sound-production component refuses it. So the stated state,
/// the tuning a receiver is sent and the sound agree to the last bit.
fn binary32_tuning(tuning: DtTuningDto) -> Result<DtTuningDto, String> {
    let limits = tuning_limits()?;
    let project = |value: f64, (min, max): (f32, f32), name: &str| {
        let projected = value as f32;
        if projected.is_finite() && (min..=max).contains(&projected) {
            Ok(f64::from(projected))
        } else {
            Err(format!("the prepared {name} {value} is outside {min} to {max}"))
        }
    };
    Ok(DtTuningDto {
        generator_cents: project(tuning.generator_cents, limits.generator_cents, "generator")?,
        period_cents: project(tuning.period_cents, limits.period_cents, "period")?,
        reference_tone_hz: project(tuning.reference_tone_hz, limits.reference_tone_hz, "Reference Pitch")?,
        ..tuning
    })
}

/// The tuning of the MeloPresto Sound free play starts in, as its file
/// states it.
pub(crate) fn default_sound_tuning(library: &JammerLibrary) -> Result<melo_api::MeloSoundTuningDto, String> {
    library
        .sound_texts()
        .filter_map(|text| melo_api::read_melo_sound_json_str(text).ok())
        .find(|sound| sound.meta.name == DEFAULT_SOUND_NAME)
        .map(|sound| sound.tuning)
        .ok_or_else(|| format!("the library has no MeloPresto Sound {DEFAULT_SOUND_NAME}"))
}

/// The stated tuning state and what is read with it. See the module's
/// header for which thread writes it and which reads it.
pub(crate) struct StatedTuning {
    state: DtSnapshotDto,
    temperament: TemperamentData,
    /// The code the Kernel's live-parameter table gives the state's prime limit.
    prime_limit_code: f32,
    /// The prepared tuning choices, each as MeloPresto Synth holds it.
    prepared: Vec<DtTuningDto>,
    /// The stated temperament's definition at each other prime limit, with
    /// its fingerprint and its code, for the debug bridge, which can set the
    /// prime limit while the jammer plays. Made on the control thread.
    #[cfg(feature = "jammer-debug-param-bridge")]
    other_prime_limits: Vec<(f32, melo_api::DtDefinitionDto, melo_api::TemperamentFingerprintDto)>,
}

impl StatedTuning {
    /// Free play: no stated state was given, and the jammer plays in the
    /// tuning of the sound it starts on (the Kernel's syntonic definition at
    /// that sound's prime limit; `melo_realtime_session::melo_support_unprepared_state`).
    /// Control thread.
    pub(crate) fn free_play(library: &JammerLibrary) -> Result<Self, String> {
        let state = melo_realtime_session::melo_support_unprepared_state(&default_sound_tuning(library)?)?;
        Self::with(library, state, Vec::new())
    }

    /// A stated state prepared for a lesson, a song or the phone, with its
    /// prepared tuning choices (at most 256). Each is checked as a
    /// synthesizer would be prepared from it, and a state no temperament of the library
    /// has the exact definition of is refused. Control thread.
    pub(crate) fn prepared(library: &JammerLibrary, snapshot: &DtSnapshotDto, tunings: &[DtTuningDto]) -> Result<Self, String> {
        if tunings.len() > 256 {
            return Err("At most 256 prepared tuning presets are supported".into());
        }
        let requested = melo_api::validate_realtime_snapshot(snapshot.clone())?;
        let state = Self::as_held(&requested, requested.tuning)?;
        let prepared = tunings
            .iter()
            .map(|&tuning| {
                let mut wanted = requested.clone();
                wanted.tuning = tuning;
                let wanted = melo_api::validate_realtime_snapshot(wanted)?;
                Self::as_held(&wanted, tuning).map(|held| held.tuning)
            })
            .collect::<Result<Vec<_>, String>>()?;
        Self::with(library, state, prepared)
    }

    /// `requested` at `tuning` as MeloPresto Synth holds it, checked to be the
    /// requested state.
    fn as_held(requested: &DtSnapshotDto, tuning: DtTuningDto) -> Result<DtSnapshotDto, String> {
        let mut held = requested.clone();
        held.tuning = binary32_tuning(tuning)?;
        let held = melo_api::validate_realtime_snapshot(held)?;
        melo_api::verify_prepared_realtime_snapshot(requested, &held)?;
        Ok(held)
    }

    fn with(library: &JammerLibrary, state: DtSnapshotDto, prepared: Vec<DtTuningDto>) -> Result<Self, String> {
        // The first temperament of the library, in its order, that has the
        // state's exact definition: the Kernel refuses a temperament that
        // has another.
        let temperament = library
            .temperament_texts()
            .iter()
            .filter_map(|text| TemperamentData::from_json(text).ok())
            .find(|temperament| melo_api::note_frequency(0, 0, &state, temperament).is_ok())
            .ok_or("No temperament of the library has the stated state's exact definition")?;
        // The start's Reference Pitch is one a MeloPresto Sound accepts.
        melo_api::transposed_reference_pitch(0, 0, &state, &temperament)?;
        let prime_limit_code = tuning_limits()?
            .prime_limit_codes
            .iter()
            .find(|(limit, _)| *limit == state.definition.prime_limit)
            .map(|(_, code)| *code)
            .ok_or_else(|| format!("the Kernel has no code for prime limit {}", state.definition.prime_limit))?;
        #[cfg(feature = "jammer-debug-param-bridge")]
        let other_prime_limits = tuning_limits()?
            .prime_limit_codes
            .iter()
            .filter(|(limit, _)| *limit != state.definition.prime_limit)
            .filter_map(|&(prime_limit, code)| {
                let definition = melo_api::DtDefinitionDto { prime_limit, ..state.definition.clone() };
                melo_api::create_realtime_snapshot(definition, state.tuning, state.revision)
                    .ok()
                    .map(|other| (code, other.definition, other.fingerprint))
            })
            .collect();
        Ok(Self {
            state,
            temperament,
            prime_limit_code,
            prepared,
            #[cfg(feature = "jammer-debug-param-bridge")]
            other_prime_limits,
        })
    }

    /// Whether the stated temperament has a prime limit of exactly code
    /// `code`. Changes nothing.
    #[cfg(feature = "jammer-debug-param-bridge")]
    pub(crate) fn has_prime_limit_code(&self, code: f32) -> bool {
        code == self.prime_limit_code || self.other_prime_limits.iter().any(|(other, _, _)| *other == code)
    }

    /// Whether the stated state can take `tuning`, which the debug bridge
    /// set: each number one a MeloPresto Sound accepts and holds exactly,
    /// and the Tone Diamond point inside the diamond. Changes nothing.
    /// Allocation-free when it accepts.
    #[cfg(feature = "jammer-debug-param-bridge")]
    pub(crate) fn accepts(&self, tuning: DtTuningDto) -> bool {
        binary32_tuning(tuning).is_ok_and(|held| held == tuning) && melo_api::DtTuning::try_from(tuning).is_ok()
    }

    /// The stated state takes the prime limit of code `code`, which the
    /// debug bridge set: the definition made for it on the control thread
    /// is swapped in. Returns whether the stated temperament has one.
    /// Callback: no allocation.
    #[cfg(feature = "jammer-debug-param-bridge")]
    pub(crate) fn at_prime_limit_code(&mut self, code: f32) -> bool {
        if code == self.prime_limit_code {
            return true;
        }
        let Some((other_code, definition, fingerprint)) =
            self.other_prime_limits.iter_mut().find(|(other_code, _, _)| *other_code == code)
        else {
            return false;
        };
        std::mem::swap(&mut self.state.definition, definition);
        std::mem::swap(&mut self.state.fingerprint, fingerprint);
        std::mem::swap(&mut self.prime_limit_code, other_code);
        true
    }

    /// The stated state now.
    pub(crate) fn state(&self) -> &DtSnapshotDto {
        &self.state
    }

    /// The name of the stated state's temperament in the library.
    #[cfg(feature = "jammer-debug-param-bridge")]
    pub(crate) fn temperament_name(&self) -> &str {
        self.temperament.name()
    }

    /// The code the Kernel's live-parameter table gives the stated prime limit.
    pub(crate) fn prime_limit_code(&self) -> f32 {
        self.prime_limit_code
    }

    /// The Reference Pitch's frequency, as a binary32 number.
    pub(crate) fn reference_pitch_hz(&self) -> f32 {
        self.state.tuning.reference_tone_hz as f32
    }

    /// The tuning after a key change by `delta_n_per` periods and
    /// `delta_n_gen` generators, or `None` when the Reference Pitch would
    /// leave the range a MeloPresto Sound accepts. Changes nothing.
    /// Allocation-free when it is accepted.
    pub(crate) fn after_key_change(&self, delta_n_per: i32, delta_n_gen: i32) -> Option<DtTuningDto> {
        let reference_tone_hz =
            melo_api::transposed_reference_pitch(delta_n_per, delta_n_gen, &self.state, &self.temperament).ok()?;
        Some(DtTuningDto { reference_tone_hz, ..self.state.tuning })
    }

    /// The prepared tuning choice `index`, if there is one.
    pub(crate) fn prepared_tuning(&self, index: u16) -> Option<DtTuningDto> {
        self.prepared.get(usize::from(index)).copied()
    }

    /// The stated state's tuning becomes `tuning`, at `revision`. Callback:
    /// writes six numbers in place.
    pub(crate) fn restate(&mut self, tuning: DtTuningDto, revision: u64) {
        self.state.tuning = tuning;
        self.state.revision = revision;
    }

    /// The revision the performance is at: every change of tuning raises it.
    /// Callback: one store.
    pub(crate) fn at_revision(&mut self, revision: u64) {
        self.state.revision = revision;
    }

    /// The record of 2032 note `note` starting under the stated state, or
    /// `None` when it is refused: a number the 2032 table does not hold, a
    /// position outside the note-class range (the table's 32 notes of
    /// generator count -18), or anything `melo_api::note_start_event`
    /// refuses. Its sounding pitch is the note's pitch bent by the Blue Axis
    /// position in `expression`. Allocation-free when it is accepted.
    pub(crate) fn note_start(
        &self,
        note: u16,
        strength: f32,
        expression: &ExpressionSnapshotDto,
        sequence: u64,
        voice_token: u64,
    ) -> Option<ExportEventDto> {
        let place = melo_api::dtf0_jk_pair(note)?;
        melo_api::note_start_event(
            i32::from(place.j),
            i32::from(place.k),
            strength,
            expression,
            &self.state,
            &self.temperament,
            sequence,
            voice_token,
        )
        .ok()
    }
}

/// The record of the note of voice `voice_token` ending, numbered
/// `sequence`, under the stated state's revision `snapshot_revision`. The
/// Kernel has no stateless constructor for a note end; the record's fields
/// are public, and a test holds it to the record the Kernel's
/// sound-production component gives for a note's end, field for field.
pub(crate) fn note_end_event(sequence: u64, voice_token: u64, snapshot_revision: u64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind: ExportEventKindDto::NoteEnd,
        voice_token: Some(voice_token),
        lattice: None,
        sounding_pitch: None,
        strength: None,
        expression: None,
        snapshot_revision,
    }
}

/// The record of a change of tuning, numbered `sequence`, at
/// `snapshot_revision`. The Kernel has no stateless constructor for it; the
/// record's fields are public, and a test holds it to the Kernel's own
/// reading of such a record.
pub(crate) fn tuning_event(sequence: u64, snapshot_revision: u64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind: ExportEventKindDto::Snapshot,
        voice_token: None,
        lattice: None,
        sounding_pitch: None,
        strength: None,
        expression: None,
        snapshot_revision,
    }
}

/// Which held note's voice the next note takes: with every voice the
/// chosen synthesizer states (`capacity`) held, the oldest held note, the one
/// with the lowest voice token. `voices` holds `(note, voice token)` per
/// held note. The caller ends that note explicitly before the new one
/// starts (`Specs/MeloPresto_Jammer_Spec.md` section 4.6). A synthesizer that
/// states no count is never asked this: the engine invents no limit for it.
pub(crate) fn voice_taken_by_next_note(voices: &[Option<(u16, u64)>], capacity: usize) -> Option<usize> {
    if voices.iter().flatten().count() < capacity {
        return None;
    }
    voices
        .iter()
        .enumerate()
        .filter_map(|(index, voice)| voice.map(|(_, token)| (index, token)))
        .min_by_key(|(_, token)| *token)
        .map(|(index, _)| index)
}
