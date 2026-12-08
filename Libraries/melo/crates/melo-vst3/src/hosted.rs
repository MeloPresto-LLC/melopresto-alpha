// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! One note's exact pitch as VST3's own note events, for a plug-in loaded by
//! a MeloPresto application.
//!
//! A VST3 note-on carries a MIDI 1.0 key number, a `tuning` field (an offset
//! in cents for that one note) and a note id. A later tuning note expression,
//! addressed by note id, changes that note's offset while it sounds.
//! Unmodified plug-ins obey these in two measured ways, and a receiver profile
//! says which:
//!
//! - `NoteOnTuning`: the plug-in reads the `tuning` field and ignores the
//!   tuning note expression. The field carries the cents. A held note cannot
//!   be given a new pitch.
//! - `TuningExpression`: the plug-in follows the tuning note expression. The
//!   field is zero and the expression carries the whole offset with every
//!   note-on, zero included, so that the offset is never counted twice and a
//!   reused voice never keeps the previous note's offset.
//!
//! Like the rest of this crate, this is a pure wire codec (`KERN-013`): the
//! caller hands it the key number and the cents, and it allocates nothing
//! (`RT-001`).

use crate::{cents_to_vst3_tuning_normalized, VST3_NOTE_EXPRESSION_TUNING_TYPE_ID};

/// The widest offset the tuning note expression can state, each way.
const TUNING_EXPRESSION_RANGE_CENTS: f64 = 12_000.0;

/// Which of VST3's per-note pitch inputs a plug-in obeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedTuningMode {
    NoteOnTuning,
    TuningExpression,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedEventKind {
    NoteOn,
    NoteOff,
    NoteExpression,
}

/// One VST3 note event, in the fields a carrier copies into the plug-in's
/// event list. Fields a kind does not use are zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostedEvent {
    pub kind: HostedEventKind,
    pub note_id: i32,
    pub channel: i16,
    pub key_number: i16,
    /// The note-on's `tuning` field, in cents.
    pub tuning_cents: f32,
    pub velocity: f32,
    pub expression_type_id: u32,
    /// The note expression's value, normalized to 0 through 1.
    pub expression_value: f64,
}

impl HostedEvent {
    const fn empty(kind: HostedEventKind, note_id: i32) -> Self {
        Self {
            kind,
            note_id,
            channel: 0,
            key_number: 0,
            tuning_cents: 0.0,
            velocity: 0.0,
            expression_type_id: 0,
            expression_value: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedError {
    /// VST3 addresses a note expression by note id; a note without one cannot
    /// be told from another note with the same key number.
    NoteIdMissing,
    KeyNumberOutOfRange,
    CentsOutOfRange,
    VelocityOutOfRange,
    /// The note-on `tuning` field cannot move a note that is already sounding.
    HeldNotePitchChangeUnsupported,
}

impl core::fmt::Display for HostedError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NoteIdMissing => "the note has no VST3 note id",
            Self::KeyNumberOutOfRange => "the key number is outside 0 through 127",
            Self::CentsOutOfRange => "the offset in cents is outside what the VST3 event can carry",
            Self::VelocityOutOfRange => "the velocity is outside 0 through 1",
            Self::HeldNotePitchChangeUnsupported => {
                "this plug-in reads pitch only at note-on, so a held note cannot be given a new pitch"
            }
        })
    }
}

impl std::error::Error for HostedError {}

/// Up to `N` events, in the order a carrier delivers them at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostedBatch<const N: usize> {
    events: [HostedEvent; N],
    len: usize,
}

impl<const N: usize> HostedBatch<N> {
    fn new() -> Self {
        Self {
            events: [HostedEvent::empty(HostedEventKind::NoteOff, 0); N],
            len: 0,
        }
    }

    fn push(&mut self, event: HostedEvent) {
        self.events[self.len] = event;
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[HostedEvent] {
        &self.events[..self.len]
    }
}

fn expression(note_id: i32, cents: f64) -> Result<HostedEvent, HostedError> {
    if !cents.is_finite() || cents.abs() > TUNING_EXPRESSION_RANGE_CENTS {
        return Err(HostedError::CentsOutOfRange);
    }
    Ok(HostedEvent {
        expression_type_id: VST3_NOTE_EXPRESSION_TUNING_TYPE_ID,
        expression_value: cents_to_vst3_tuning_normalized(cents),
        ..HostedEvent::empty(HostedEventKind::NoteExpression, note_id)
    })
}

/// Starts a note at `key_number` sounding `cents` away from that key's 12-TET
/// pitch. `velocity` is 0 through 1.
pub fn hosted_note_on(
    mode: HostedTuningMode,
    note_id: i32,
    key_number: i16,
    cents: f64,
    velocity: f32,
) -> Result<HostedBatch<2>, HostedError> {
    if note_id < 0 {
        return Err(HostedError::NoteIdMissing);
    }
    if !(0..=127).contains(&key_number) {
        return Err(HostedError::KeyNumberOutOfRange);
    }
    if !cents.is_finite() {
        return Err(HostedError::CentsOutOfRange);
    }
    if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
        return Err(HostedError::VelocityOutOfRange);
    }
    let mut note_on = HostedEvent {
        key_number,
        velocity,
        ..HostedEvent::empty(HostedEventKind::NoteOn, note_id)
    };
    let mut batch = HostedBatch::new();
    match mode {
        HostedTuningMode::NoteOnTuning => {
            note_on.tuning_cents = cents as f32;
            batch.push(note_on);
        }
        HostedTuningMode::TuningExpression => {
            let expression = expression(note_id, cents)?;
            batch.push(note_on);
            batch.push(expression);
        }
    }
    Ok(batch)
}

/// Ends the note with this id.
pub fn hosted_note_off(note_id: i32, key_number: i16) -> HostedEvent {
    HostedEvent {
        key_number,
        ..HostedEvent::empty(HostedEventKind::NoteOff, note_id)
    }
}

/// Gives a held note a new offset in cents from its key number's 12-TET
/// pitch. The value is the whole offset, not a change from the last one.
pub fn hosted_pitch_update(
    mode: HostedTuningMode,
    note_id: i32,
    cents: f64,
) -> Result<HostedEvent, HostedError> {
    match mode {
        HostedTuningMode::NoteOnTuning => Err(HostedError::HeldNotePitchChangeUnsupported),
        HostedTuningMode::TuningExpression => {
            if note_id < 0 {
                return Err(HostedError::NoteIdMissing);
            }
            expression(note_id, cents)
        }
    }
}
