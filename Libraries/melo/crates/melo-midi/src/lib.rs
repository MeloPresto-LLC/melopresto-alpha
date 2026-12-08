// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Pure MIDI codecs for MeloPresto real-time export.
//!
//! The crate owns protocol projection and encoding, bounded allocation and
//! reference decoding. It owns no device input or output and performs no
//! Kernel pitch arithmetic.

#![forbid(unsafe_code)]

mod ci;
mod key_table_projector;
mod lattice_metadata;
mod midi1;
mod mpe_projector;
mod native;
mod projection;
mod receiver;
mod recovery;
mod ump;

pub use ci::*;
pub use key_table_projector::*;
pub use lattice_metadata::*;
pub use midi1::*;
pub use mpe_projector::*;
pub use native::*;
pub use projection::*;
pub use receiver::*;
pub use recovery::*;
pub use ump::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiError {
    AccidentalBankOverflow,
    Disconnected,
    IncompleteMessage,
    IntegrityMismatch,
    InvalidIdentity,
    InvalidMessage,
    InverseUndefined,
    NoteOutOfRange,
    OrganizationIdentityMissing,
    /// A bounded queue or buffer is full: `max` is its bound, counted as the
    /// queue counts (packets, bytes or entries).
    QueueFull { max: usize },
    SequenceGap,
    StaleRevision,
    Timeout,
    UnmatchedNoteOff,
    /// A note start with no free voice: `max` is the number of voices the
    /// encoder or receiver holds at once.
    VoiceCapacityExhausted { max: usize },
}

/// One plain sentence per refusal, for logs; `melo-api` gives each variant
/// its code.
impl std::fmt::Display for MidiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AccidentalBankOverflow => {
                "the note's accidental lies outside the accidental banks MIDI can carry"
            }
            Self::Disconnected => "the MIDI connection is closed",
            Self::IncompleteMessage => "the MIDI message is incomplete",
            Self::IntegrityMismatch => "the MIDI message's integrity check does not match its contents",
            Self::InvalidIdentity => "a MIDI identifier is outside its allowed range",
            Self::InvalidMessage => "the MIDI message is malformed",
            Self::InverseUndefined => "the MIDI note number names no single lattice note",
            Self::NoteOutOfRange => "the pitch is outside the range the MIDI message can carry",
            Self::OrganizationIdentityMissing => {
                "a publishable organization identity is required for this MIDI output"
            }
            Self::QueueFull { .. } => "the bounded MIDI packet queue is full",
            Self::SequenceGap => "the MIDI message stream is out of sequence",
            Self::StaleRevision => "the MIDI message carries a stale state revision",
            Self::Timeout => "the MIDI exchange timed out",
            Self::UnmatchedNoteOff => "no active MIDI voice matches this note end",
            Self::VoiceCapacityExhausted { .. } => "every MIDI voice slot is in use",
        })
    }
}

impl std::error::Error for MidiError {}

pub type Result<T> = std::result::Result<T, MidiError>;

mod sysex7;
pub use sysex7::{sysex7_ump_encode, SysEx7Assembler};
