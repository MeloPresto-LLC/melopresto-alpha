// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Singer as the second plug-in of this library: MeloSinger, the
//! singing instrument of the desktop VST3 plug-in (the same core and the
//! same voice), under MeloPresto Support (`melosinger_support::StatedSinger`).
//! The host states the tuning state and each note's place on the lattice;
//! the singer computes each pitch itself with the Kernel and sings the solfa
//! syllable of the note's note-class.
//!
//! What each operation of the wire becomes (`crate::wire` makes the same
//! operations for both plug-ins):
//! - a lattice note start and a note end: `note_start` and `note_end`;
//! - a whole stated state: `prepare`, on the native worker, with every note
//!   ended, as MeloPresto Synth prepares its own;
//! - a change of tuning: `restate`, at the next revision (the operation
//!   carries none: the receiving port has already put the changes in order);
//! - the Blue Axis position of an expression: `express`. Arousal, motion
//!   vibrato and tremolo have nothing to move in a sung voice and are not used;
//! - a note that comes with a pitch and no place on the lattice (a host that
//!   sends plain MIDI or MPE (MIDI Polyphonic Expression)): the note has no
//!   note-class, so it is sung as the VST3 instrument sings a note with none,
//!   on the fallback syllable Do, at the pitch the words give, and follows
//!   its own pitch bend;
//! - the level parameter: the output level (0.8 at first, the VST3
//!   wrapper's default volume).
//! Each operation is applied at its sample offset inside the block, in the
//! incoming packet order for operations of one offset. The one channel of
//! the voice goes to both outputs. A note's release (up to 80 ms) sounds
//! for as long as the host goes on asking for blocks; AAP has no statement
//! of a tail. The state a host can save and restore is the level.

use crate::engine::{Control, Engine};
use melo_synth_bridge::melo_synth::registry::{PARAM_BLUE_AXIS, PARAM_OUTPUT_VOLUME};
use melo_synth_bridge::melo_synth::{SynthOp, TimedOp};
use melosinger_support::{StatedSinger, DEFAULT_LEVEL};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// The plug-in's identity in AAP.
pub const SINGER_NAME: &str = "MeloPresto Singer";
pub const SINGER_UNIQUE_ID: &str = "urn:org.melopresto/singer";
/// The notes MeloPresto Singer sings at once (the core's voices); the 33rd
/// is not sung.
pub const SINGER_VOICES: usize = melosinger_support::VOICES;
/// The sample rates MeloSinger accepts.
pub const SINGER_MIN_SAMPLE_RATE_HZ: f64 = 22_050.0;
/// The notes whose wire voice is remembered at once: held notes, and room
/// for a host that starts more than are sung.
const SLOTS: usize = 64;
const NO_VOICE: u32 = u32::MAX;
/// The most operations of one block put in order (`crate::wire::OPS_CAPACITY`).
const ORDER_CAPACITY: usize = crate::wire::OPS_CAPACITY;

/// The level a host states, shared by the audio side and the off-thread side.
pub struct SingerControl {
    level: Arc<AtomicU32>,
}

impl SingerControl {
    /// The output level, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Acquire))
    }
}

impl Control for SingerControl {
    fn request_preset(&self, index: u32) -> Result<(), String> {
        Err(format!("MeloPresto Singer has no presets (preset {index} asked)"))
    }

    /// The level, as four bytes (a binary32 number, least significant byte first).
    fn state_bytes(&self) -> Vec<u8> {
        self.level().to_le_bytes().to_vec()
    }

    fn state_apply(&self, bytes: &[u8]) -> Result<(), String> {
        let Ok(four) = <[u8; 4]>::try_from(bytes) else {
            return Err(format!("{} bytes; the state is a level of four bytes", bytes.len()));
        };
        let level = f32::from_le_bytes(four);
        if !level.is_finite() || !(0.0..=1.0).contains(&level) {
            return Err(format!("a level of {level}; it lies from 0 to 1"));
        }
        self.level.store(level.to_bits(), Ordering::Release);
        Ok(())
    }
}

/// MeloSinger under MeloPresto Support, as an instance's engine.
pub struct SingerEngine {
    /// The data of every temperament of the library, read once.
    temperaments: Vec<melo_api::TemperamentData>,
    /// The stated state now, and which temperament of the library is its own.
    state: melo_api::DtSnapshotDto,
    temperament: usize,
    singer: Option<StatedSinger>,
    sample_rate: f64,
    /// The wire's voice of each note the singer was asked to start; the
    /// place in this list is the note's name in the singer.
    slots: [u32; SLOTS],
    /// For a note that came with a pitch alone, that pitch; 0 for a note on
    /// the lattice.
    start_hz: [f64; SLOTS],
    /// The block's operations in the order they apply.
    order: Vec<u16>,
    level: Arc<AtomicU32>,
}

impl SingerEngine {
    /// The singer with the library's temperaments, under the state it sings
    /// in until a host states one: that of the MeloPresto Sound MeloPresto
    /// Synth starts on, as `melo_realtime_session::melo_support_unprepared_state`
    /// gives it. (Before a host states a state no lattice note reaches the
    /// singer, so that state gives no note its pitch.)
    pub fn new(library: &str) -> Result<(Self, SingerControl), String> {
        let texts = melo_api::read_sound_library_text(library).map_err(|error| error.to_string())?;
        let temperaments = texts
            .temperaments
            .iter()
            .map(|text| melo_api::TemperamentData::from_json(text).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, String>>()?;
        let tuning = texts
            .sounds
            .iter()
            .filter_map(|(_, text)| melo_api::read_melo_sound_json_str(text).ok())
            .find(|sound| sound.meta.name == crate::plugin::DEFAULT_SOUND_NAME)
            .map(|sound| sound.tuning)
            .ok_or_else(|| format!("the library has no MeloPresto Sound {}", crate::plugin::DEFAULT_SOUND_NAME))?;
        let state = melo_realtime_session::melo_support_unprepared_state(&tuning)?;
        let temperament = Self::temperament_of(&temperaments, &state)?;
        let level = Arc::new(AtomicU32::new(DEFAULT_LEVEL.to_bits()));
        Ok((
            Self {
                temperaments,
                state,
                temperament,
                singer: None,
                sample_rate: 0.0,
                slots: [NO_VOICE; SLOTS],
                start_hz: [0.0; SLOTS],
                order: Vec::with_capacity(ORDER_CAPACITY),
                level: Arc::clone(&level),
            },
            SingerControl { level },
        ))
    }

    /// The first temperament of the library that has the state's exact
    /// definition, as the Kernel says (it refuses a temperament that has another).
    fn temperament_of(temperaments: &[melo_api::TemperamentData], state: &melo_api::DtSnapshotDto) -> Result<usize, String> {
        temperaments
            .iter()
            .position(|temperament| melo_api::note_frequency(0, 0, state, temperament).is_ok())
            .ok_or_else(|| "no temperament of the library has the stated state's exact definition".to_string())
    }

    /// The singer, once prepared.
    pub fn singer(&self) -> Option<&StatedSinger> {
        self.singer.as_ref()
    }

    /// The sample rate the singer is prepared for.
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// How many notes are held.
    pub fn held_notes(&self) -> usize {
        self.singer.as_ref().map_or(0, StatedSinger::held_notes)
    }

    /// The note name (a place in `slots`) of wire voice `voice`.
    fn slot_of(slots: &[u32; SLOTS], voice: u32) -> Option<usize> {
        slots.iter().position(|held| *held == voice)
    }

    /// One operation, now.
    fn apply(singer: &mut StatedSinger, slots: &mut [u32; SLOTS], start_hz: &mut [f64; SLOTS], state: &mut melo_api::DtSnapshotDto, level: &AtomicU32, op: SynthOp) {
        match op {
            SynthOp::LatticeNoteStart { voice, n_per, n_gen, strength } => {
                let Some(slot) = Self::slot_of(slots, voice).or_else(|| Self::slot_of(slots, NO_VOICE)) else {
                    return;
                };
                // A refused note that took a new place gives it back; a note
                // already held under the voice stays held when its re-press is refused.
                let was_held = slots[slot] == voice;
                if singer.note_start(slot as u16, n_per, n_gen, strength).is_ok() {
                    slots[slot] = voice;
                    start_hz[slot] = 0.0;
                } else if !was_held {
                    slots[slot] = NO_VOICE;
                }
            }
            SynthOp::NoteStart { voice, frequency_hz, strength } => {
                let Some(slot) = Self::slot_of(slots, voice).or_else(|| Self::slot_of(slots, NO_VOICE)) else {
                    return;
                };
                let was_held = slots[slot] == voice;
                if singer.note_start_at_pitch(slot as u16, frequency_hz, strength).is_ok() {
                    slots[slot] = voice;
                    start_hz[slot] = frequency_hz;
                } else if !was_held {
                    slots[slot] = NO_VOICE;
                }
            }
            SynthOp::NoteEnd { voice } => {
                if let Some(slot) = Self::slot_of(slots, voice) {
                    let _ = singer.note_end(slot as u16);
                    slots[slot] = NO_VOICE;
                }
            }
            SynthOp::NotePitchOffset { voice, cents } => {
                if let Some(slot) = Self::slot_of(slots, voice).filter(|slot| start_hz[*slot] > 0.0) {
                    let hz = start_hz[slot] * 2f64.powf(f64::from(cents) / 1200.0);
                    if singer.note_pitch(slot as u16, hz).is_err() {
                        // The singer ended it: its pitch left what it sings.
                        slots[slot] = NO_VOICE;
                    }
                }
            }
            SynthOp::Tuning(tuning) => {
                let revision = singer.state().revision.saturating_add(1);
                if singer.restate(tuning, revision).is_ok() {
                    state.tuning = tuning;
                    state.revision = revision;
                }
            }
            SynthOp::Param { id: PARAM_BLUE_AXIS, plain } => {
                let expression = melo_api::ExpressionSnapshotDto { blue_axis: plain as f32, ..singer.expression() };
                let _ = singer.express(expression);
            }
            SynthOp::Param { id: PARAM_OUTPUT_VOLUME, plain } => {
                if plain.is_finite() {
                    let stated = (plain as f32).clamp(0.0, 1.0);
                    level.store(stated.to_bits(), Ordering::Release);
                    singer.set_level(stated);
                }
            }
            SynthOp::AllNotesOff => {
                for (slot, held) in slots.iter_mut().enumerate() {
                    if *held != NO_VOICE {
                        let _ = singer.note_end(slot as u16);
                        *held = NO_VOICE;
                    }
                }
            }
            SynthOp::Reset => {
                singer.all_notes_off();
                *slots = [NO_VOICE; SLOTS];
            }
            // Arousal and every other parameter of MeloPresto Synth, motion
            // vibrato and tremolo: nothing of a sung voice follows them. A
            // lattice position attached to a held note: the wire makes none.
            SynthOp::Param { .. } | SynthOp::MotionVibrato(_) | SynthOp::Tremolo(_) | SynthOp::NoteLattice { .. } => {}
        }
    }
}

impl Engine for SingerEngine {
    type Control = SingerControl;

    fn prepare(&mut self, sample_rate: f64, _max_frames: u32) -> Result<(), String> {
        // Unprepared until this succeeds: a refused rate leaves no singer.
        self.singer = None;
        self.slots = [NO_VOICE; SLOTS];
        let mut singer = StatedSinger::new(sample_rate, self.state.clone(), self.temperaments[self.temperament].clone())?;
        singer.set_level(f32::from_bits(self.level.load(Ordering::Acquire)));
        self.sample_rate = sample_rate;
        self.singer = Some(singer);
        Ok(())
    }

    fn is_prepared(&self) -> bool {
        self.singer.is_some()
    }

    fn reset(&mut self) {
        if let Some(singer) = self.singer.as_mut() {
            singer.all_notes_off();
        }
        self.slots = [NO_VOICE; SLOTS];
    }

    fn prepare_stated(&mut self, snapshot: melo_api::DtSnapshotDto) -> Result<(), String> {
        let temperament = Self::temperament_of(&self.temperaments, &snapshot)?;
        match self.singer.as_mut() {
            Some(singer) => singer.prepare(snapshot.clone(), self.temperaments[temperament].clone())?,
            // Not prepared for a sample rate yet: the state is checked as the
            // singer checks it, and waits for `prepare`.
            None => drop(StatedSinger::new(48_000.0, snapshot.clone(), self.temperaments[temperament].clone())?),
        }
        self.state = snapshot;
        self.temperament = temperament;
        self.slots = [NO_VOICE; SLOTS];
        Ok(())
    }

    fn render(&mut self, ops: &[TimedOp], left: &mut [f32], right: &mut [f32], frames: usize) -> bool {
        let Self { singer, slots, start_hz, order, level, state, .. } = self;
        let Some(singer) = singer.as_mut() else {
            return false;
        };
        let frames = frames.min(left.len()).min(right.len());
        // The level a host stated off the audio thread (its saved state).
        singer.set_level(f32::from_bits(level.load(Ordering::Acquire)));
        order.clear();
        order.extend((0..ops.len().min(ORDER_CAPACITY)).map(|index| index as u16));
        order.sort_unstable_by_key(|index| {
            let op = &ops[usize::from(*index)];
            (op.sample_offset, *index)
        });
        let mut at = 0;
        for index in order.iter() {
            let op = ops[usize::from(*index)];
            let offset = (op.sample_offset as usize).min(frames);
            if offset > at {
                singer.render(&mut left[at..offset]);
                at = offset;
            }
            Self::apply(singer, slots, start_hz, state, level, op.op);
        }
        singer.render(&mut left[at..frames]);
        right[..frames].copy_from_slice(&left[..frames]);
        true
    }
}
