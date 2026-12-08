// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Pure Open Sound Control codecs for MeloPresto real-time export.
//!
//! The crate owns packet encoding, native and mapped projection, OSCQuery
//! descriptions, bounded datagram staging, and reference decoding. It owns no
//! sockets or browser objects and performs no Kernel pitch arithmetic.

#![forbid(unsafe_code)]

mod legacy;
mod native;
mod packet;
mod query;
mod receiver;

pub use legacy::*;
pub use native::*;
pub use packet::*;
pub use query::*;
pub use receiver::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscError {
    Backpressure,
    ConflictingRevision,
    FingerprintMismatch,
    InvalidAddress,
    InvalidPacket,
    InvalidString,
    LatticeOutOfScope,
    MessageTooLarge,
    MissingState,
    NonstandardTypeTag,
    StaleRevision,
    UnmatchedNoteOff,
    /// A note start with no free voice: `max` is the number of voices the
    /// encoder or receiver holds at once.
    VoiceCapacityExhausted { max: usize },
}

/// One plain sentence per refusal, for logs; `melo-api` gives each variant
/// its code.
impl std::fmt::Display for OscError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Backpressure => "the bounded OSC datagram queue is full",
            Self::ConflictingRevision => {
                "the OSC tuning state reuses a revision with different contents"
            }
            Self::FingerprintMismatch => {
                "the OSC temperament fingerprint does not match the exact definition"
            }
            Self::InvalidAddress => "the OSC address is malformed",
            Self::InvalidPacket => "the OSC packet is malformed",
            Self::InvalidString => "an OSC string argument is malformed or holds an unsupported value",
            Self::LatticeOutOfScope => "the note's generator count is outside the range OSC carries",
            Self::MessageTooLarge => "the OSC message is larger than its datagram allows",
            Self::MissingState => "no OSC tuning state has been received",
            Self::NonstandardTypeTag => "the OSC packet uses a nonstandard type tag or a bundle",
            Self::StaleRevision => "the OSC message carries a stale state revision",
            Self::UnmatchedNoteOff => "no active OSC voice matches this note end",
            Self::VoiceCapacityExhausted { .. } => "every OSC voice slot is in use",
        })
    }
}

impl std::error::Error for OscError {}

pub type Result<T> = std::result::Result<T, OscError>;
