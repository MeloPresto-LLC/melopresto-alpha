// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{
    decode_tuning_state, float_arg, int_arg, parse_note_address, string_arg, OscError, OscMessage,
    OscValue, Result, TUNING_STATE_ADDRESS,
};
use melo_realtime_export::{DtSnapshot, ExpressionSnapshot, LatticePoint};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceivedOscVoice {
    pub wire_voice_slot: i32,
    pub player: u8,
    pub lattice: LatticePoint,
    pub strength: f32,
    pub frequency_hz: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscReceiverCommit {
    Tuning { revision_gap: bool },
    DuplicateTuning,
    NoteStarted,
    NoteEnded,
    Expression,
    Diagnostic,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeOscReferenceReceiver<const V: usize> {
    snapshot: Option<DtSnapshot>,
    voices: [Option<ReceivedOscVoice>; V],
    expression: Option<ExpressionSnapshot>,
    refresh_required: bool,
}

impl<const V: usize> NativeOscReferenceReceiver<V> {
    pub const fn new() -> Result<Self> {
        if V == 0 {
            return Err(OscError::InvalidPacket);
        }
        Ok(Self {
            snapshot: None,
            voices: [None; V],
            expression: None,
            refresh_required: true,
        })
    }

    pub fn ingest_datagram(&mut self, bytes: &[u8]) -> Result<OscReceiverCommit> {
        let message = OscMessage::decode(bytes)?;
        self.ingest_message(&message)
    }

    pub fn ingest_message(&mut self, message: &OscMessage) -> Result<OscReceiverCommit> {
        if message.address == TUNING_STATE_ADDRESS {
            return self.apply_tuning(decode_tuning_state(message)?);
        }
        if let Some(player) = parse_note_address(&message.address, "/note/on") {
            return self.apply_note_on(player, message);
        }
        if let Some(player) = parse_note_address(&message.address, "/note/off") {
            return self.apply_note_off(player, message);
        }
        if let Some(player) = parse_note_address(&message.address, "/expression") {
            return self.apply_expression(player, message);
        }
        if message.address == crate::DIAGNOSTIC_ADDRESS {
            return Ok(OscReceiverCommit::Diagnostic);
        }
        Err(OscError::InvalidAddress)
    }

    pub fn reconnect(&mut self) {
        self.snapshot = None;
        self.voices.fill(None);
        self.expression = None;
        self.refresh_required = true;
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().flatten().count()
    }

    pub const fn refresh_required(&self) -> bool {
        self.refresh_required
    }

    pub fn snapshot(&self) -> Option<&DtSnapshot> {
        self.snapshot.as_ref()
    }

    fn apply_tuning(&mut self, snapshot: DtSnapshot) -> Result<OscReceiverCommit> {
        let current_revision = self
            .snapshot
            .as_ref()
            .map(DtSnapshot::revision)
            .unwrap_or(0);
        if snapshot.revision() < current_revision {
            return Err(OscError::StaleRevision);
        }
        if snapshot.revision() == current_revision && current_revision != 0 {
            return if self.snapshot.as_ref() == Some(&snapshot) {
                Ok(OscReceiverCommit::DuplicateTuning)
            } else {
                Err(OscError::ConflictingRevision)
            };
        }
        let revision_gap = current_revision != 0 && snapshot.revision() != current_revision + 1;
        self.snapshot = Some(snapshot);
        self.refresh_required = revision_gap;
        Ok(OscReceiverCommit::Tuning { revision_gap })
    }

    fn check_revision(&self, message: &OscMessage, index: usize) -> Result<()> {
        let revision = self
            .snapshot
            .as_ref()
            .ok_or(OscError::MissingState)?
            .revision();
        if string_arg(message, index)? != revision.to_string() {
            return Err(OscError::StaleRevision);
        }
        Ok(())
    }

    fn apply_note_on(&mut self, player: u8, message: &OscMessage) -> Result<OscReceiverCommit> {
        if message.type_tags() != ",iiifsf" || message.arguments.len() != 6 {
            return Err(OscError::InvalidPacket);
        }
        self.check_revision(message, 4)?;
        let wire_voice_slot = int_arg(message, 0)?;
        let lattice = LatticePoint::new(int_arg(message, 1)?, int_arg(message, 2)?);
        crate::native::validate_n_gen_scope(lattice.n_gen())?;
        if wire_voice_slot <= 0 {
            return Err(OscError::InvalidPacket);
        }
        let strength = float_arg(message, 3)?;
        let frequency_hz = float_arg(message, 5)?;
        if !(0.0..=1.0).contains(&strength) || frequency_hz <= 0.0 {
            return Err(OscError::InvalidPacket);
        }
        if self
            .voices
            .iter()
            .flatten()
            .any(|voice| voice.wire_voice_slot == wire_voice_slot && voice.player == player)
        {
            return Err(OscError::InvalidPacket);
        }
        let slot = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(OscError::VoiceCapacityExhausted { max: V })?;
        self.voices[slot] = Some(ReceivedOscVoice {
            wire_voice_slot,
            player,
            lattice,
            strength,
            frequency_hz,
        });
        Ok(OscReceiverCommit::NoteStarted)
    }

    fn apply_note_off(&mut self, player: u8, message: &OscMessage) -> Result<OscReceiverCommit> {
        if message.type_tags() != ",i" || message.arguments.len() != 1 {
            return Err(OscError::InvalidPacket);
        }
        let wire_voice_slot = int_arg(message, 0)?;
        let slot = self
            .voices
            .iter()
            .position(|entry| {
                entry.is_some_and(|voice| {
                    voice.wire_voice_slot == wire_voice_slot && voice.player == player
                })
            })
            .ok_or(OscError::UnmatchedNoteOff)?;
        self.voices[slot] = None;
        Ok(OscReceiverCommit::NoteEnded)
    }

    fn apply_expression(&mut self, _player: u8, message: &OscMessage) -> Result<OscReceiverCommit> {
        if message.type_tags() != ",sffff" || message.arguments.len() != 5 {
            return Err(OscError::InvalidPacket);
        }
        self.check_revision(message, 0)?;
        let expression = ExpressionSnapshot::new(
            float_arg(message, 1)?,
            float_arg(message, 2)?,
            float_arg(message, 3)?,
            float_arg(message, 4)?,
        )
        .map_err(|_| OscError::InvalidPacket)?;
        self.expression = Some(expression);
        Ok(OscReceiverCommit::Expression)
    }
}

pub fn encode_diagnostic(code: i32, severity: &str, detail: &str) -> Result<OscMessage> {
    OscMessage::new(
        crate::DIAGNOSTIC_ADDRESS,
        vec![
            OscValue::Int(code),
            OscValue::String(severity.to_owned()),
            OscValue::String(detail.to_owned()),
        ],
    )
}
