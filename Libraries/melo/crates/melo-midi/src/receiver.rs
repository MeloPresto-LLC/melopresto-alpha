// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{
    decode_midi2_channel_voice, decode_native_fast, decode_sysex8_packet, project_midi2,
    DecodedMidi2ChannelVoice, Midi2ChannelVoiceKind, MidiError, NativeFastStructure,
    NativeNoteStart, NativeTuningUpdate, OrganizationIdentity, Result, UmpPacket,
};
use melo_realtime_export::{DtDefinition, ExpressionSnapshot, LatticePoint};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssembledPayload<const B: usize> {
    bytes: [u8; B],
    len: usize,
}

impl<const B: usize> AssembledPayload<B> {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysEx8Assembler<const B: usize> {
    bytes: [u8; B],
    len: usize,
    stream_id: Option<u8>,
}

impl<const B: usize> Default for SysEx8Assembler<B> {
    fn default() -> Self {
        Self {
            bytes: [0; B],
            len: 0,
            stream_id: None,
        }
    }
}

impl<const B: usize> SysEx8Assembler<B> {
    pub fn ingest(&mut self, packet: UmpPacket) -> Result<Option<AssembledPayload<B>>> {
        let fragment = decode_sysex8_packet(packet)?;
        match fragment.status {
            0 => {
                if self.stream_id.is_some() {
                    self.reset();
                    return Err(MidiError::SequenceGap);
                }
                self.append(&fragment.bytes[..fragment.len])?;
                let payload = self.finish();
                Ok(Some(payload))
            }
            1 => {
                if self.stream_id.is_some() {
                    self.reset();
                    return Err(MidiError::SequenceGap);
                }
                self.stream_id = Some(fragment.stream_id);
                self.append(&fragment.bytes[..fragment.len])?;
                Ok(None)
            }
            2 => {
                if self.stream_id != Some(fragment.stream_id) {
                    self.reset();
                    return Err(MidiError::SequenceGap);
                }
                self.append(&fragment.bytes[..fragment.len])?;
                Ok(None)
            }
            3 => {
                if self.stream_id != Some(fragment.stream_id) {
                    self.reset();
                    return Err(MidiError::SequenceGap);
                }
                self.append(&fragment.bytes[..fragment.len])?;
                let payload = self.finish();
                Ok(Some(payload))
            }
            _ => Err(MidiError::InvalidMessage),
        }
    }

    pub fn timeout(&mut self) -> Result<()> {
        if self.stream_id.is_none() {
            return Ok(());
        }
        self.reset();
        Err(MidiError::Timeout)
    }

    pub fn reset(&mut self) {
        self.len = 0;
        self.stream_id = None;
    }

    pub const fn is_partial(&self) -> bool {
        self.stream_id.is_some()
    }

    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        let Some(end) = self.len.checked_add(bytes.len()) else {
            self.reset();
            return Err(MidiError::QueueFull { max: B });
        };
        if end > B {
            self.reset();
            return Err(MidiError::QueueFull { max: B });
        }
        let target = &mut self.bytes[self.len..end];
        target.copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }

    fn finish(&mut self) -> AssembledPayload<B> {
        let payload = AssembledPayload {
            bytes: self.bytes,
            len: self.len,
        };
        self.reset();
        payload
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceivedVoice {
    pub wire_slot: u16,
    pub channel: u8,
    pub note_number: u8,
    pub lattice: LatticePoint,
    pub frequency_hz: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverCommit {
    Definition,
    Tuning { revision_gap: bool },
    DuplicateTuning,
    NoteIdentityStaged,
    NoteStarted,
    NoteEnded,
    Expression,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PendingVoice {
    note_start: NativeNoteStart,
}

/// Everything a received packet can change in a
/// [`NativeMidi2ReferenceReceiver`]: the partly assembled SysEx8 payload, the
/// tuning, the expression, the staged and sounding voices and the sequence
/// position. The definition is not in it, because no packet changes the
/// definition. Copying it asks for no memory, so a caller that renders sound
/// can take one before a block of packets and put it back if the block is
/// refused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceiverCheckpoint<const B: usize, const V: usize> {
    assembler: SysEx8Assembler<B>,
    tuning: Option<NativeTuningUpdate>,
    expression: Option<ExpressionSnapshot>,
    pending: [Option<PendingVoice>; V],
    active: [Option<ReceivedVoice>; V],
    last_event_sequence: u64,
    refresh_required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeMidi2ReferenceReceiver<const B: usize, const V: usize> {
    assembler: SysEx8Assembler<B>,
    identity: OrganizationIdentity,
    device: u8,
    definition: Option<DtDefinition>,
    tuning: Option<NativeTuningUpdate>,
    expression: Option<ExpressionSnapshot>,
    pending: [Option<PendingVoice>; V],
    active: [Option<ReceivedVoice>; V],
    last_event_sequence: u64,
    refresh_required: bool,
}

impl<const B: usize, const V: usize> NativeMidi2ReferenceReceiver<B, V> {
    pub fn new(identity: OrganizationIdentity, device: u8) -> Result<Self> {
        if B < 91 || V == 0 || device > 127 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            assembler: SysEx8Assembler::default(),
            identity,
            device,
            definition: None,
            tuning: None,
            expression: None,
            pending: [None; V],
            active: [None; V],
            last_event_sequence: 0,
            refresh_required: true,
        })
    }

    pub fn apply_definition(&mut self, definition: DtDefinition) -> ReceiverCommit {
        self.definition = Some(definition);
        self.tuning = None;
        self.expression = None;
        self.pending.fill(None);
        self.active.fill(None);
        self.refresh_required = true;
        ReceiverCommit::Definition
    }

    pub fn ingest_sysex8(&mut self, packet: UmpPacket) -> Result<Option<ReceiverCommit>> {
        let Some(payload) = self.assembler.ingest(packet)? else {
            return Ok(None);
        };
        let structure = decode_native_fast(self.identity, self.device, payload.bytes())?;
        self.apply_fast_structure(structure).map(Some)
    }

    pub fn ingest_channel_voice(&mut self, packet: UmpPacket) -> Result<ReceiverCommit> {
        let message = decode_midi2_channel_voice(packet)?;
        match message.kind {
            Midi2ChannelVoiceKind::NoteOn => self.apply_note_on(message),
            Midi2ChannelVoiceKind::NoteOff => self.apply_note_off(message),
            Midi2ChannelVoiceKind::PerNoteAssignableController
            | Midi2ChannelVoiceKind::PerNotePitchBend
            | Midi2ChannelVoiceKind::PolyPressure => Ok(ReceiverCommit::Expression),
        }
    }

    pub fn timeout(&mut self) -> Result<()> {
        let result = self.assembler.timeout();
        if result.is_err() {
            self.refresh_required = true;
        }
        result
    }

    pub fn reconnect(&mut self) {
        self.assembler.reset();
        self.pending.fill(None);
        self.active.fill(None);
        self.tuning = None;
        self.expression = None;
        self.last_event_sequence = 0;
        self.refresh_required = true;
    }

    pub fn active_voice_count(&self) -> usize {
        self.active.iter().flatten().count()
    }

    /// Stable lifecycle lookup after a validated channel-voice commit.
    pub fn active_voice(&self, wire_slot: u16) -> Option<ReceivedVoice> {
        self.active
            .iter()
            .flatten()
            .find(|voice| voice.wire_slot == wire_slot)
            .copied()
    }

    pub const fn refresh_required(&self) -> bool {
        self.refresh_required
    }

    pub fn tuning(&self) -> Option<NativeTuningUpdate> {
        self.tuning
    }

    /// The expression of the last committed expression update (arousal,
    /// Blue Axis position, motion vibrato intensity and tremolo intensity),
    /// or `None` before the first one under the current tuning definition.
    pub fn expression(&self) -> Option<ExpressionSnapshot> {
        self.expression
    }

    /// The receiver's packet-dependent state, to put back with
    /// [`Self::restore`]. Asks for no memory.
    pub fn checkpoint(&self) -> ReceiverCheckpoint<B, V> {
        ReceiverCheckpoint {
            assembler: self.assembler,
            tuning: self.tuning,
            expression: self.expression,
            pending: self.pending,
            active: self.active,
            last_event_sequence: self.last_event_sequence,
            refresh_required: self.refresh_required,
        }
    }

    /// Puts back the state a [`Self::checkpoint`] took, so the packets
    /// ingested since then leave no trace. Asks for no memory.
    pub fn restore(&mut self, checkpoint: ReceiverCheckpoint<B, V>) {
        self.assembler = checkpoint.assembler;
        self.tuning = checkpoint.tuning;
        self.expression = checkpoint.expression;
        self.pending = checkpoint.pending;
        self.active = checkpoint.active;
        self.last_event_sequence = checkpoint.last_event_sequence;
        self.refresh_required = checkpoint.refresh_required;
    }

    fn apply_fast_structure(&mut self, structure: NativeFastStructure) -> Result<ReceiverCommit> {
        match structure {
            NativeFastStructure::Tuning(update) => self.apply_tuning(update),
            NativeFastStructure::NoteStart(note_start) => self.stage_note_start(note_start),
            NativeFastStructure::Expression(update) => {
                let revision = self.tuning.ok_or(MidiError::IncompleteMessage)?.revision;
                if update.snapshot_revision != revision {
                    return Err(MidiError::StaleRevision);
                }
                self.expression = Some(update.expression);
                Ok(ReceiverCommit::Expression)
            }
        }
    }

    fn apply_tuning(&mut self, update: NativeTuningUpdate) -> Result<ReceiverCommit> {
        let definition = self
            .definition
            .as_ref()
            .ok_or(MidiError::IncompleteMessage)?;
        if definition.fingerprint().sha256() != &update.fingerprint {
            return Err(MidiError::IntegrityMismatch);
        }
        let current_revision = self.tuning.map(|state| state.revision).unwrap_or(0);
        if update.revision < current_revision {
            return Err(MidiError::StaleRevision);
        }
        if update.revision == current_revision && current_revision != 0 {
            return if self.tuning == Some(update) {
                Ok(ReceiverCommit::DuplicateTuning)
            } else {
                Err(MidiError::IntegrityMismatch)
            };
        }
        let revision_gap = current_revision != 0 && update.revision != current_revision + 1;
        self.tuning = Some(update);
        self.refresh_required = revision_gap;
        Ok(ReceiverCommit::Tuning { revision_gap })
    }

    fn stage_note_start(&mut self, note_start: NativeNoteStart) -> Result<ReceiverCommit> {
        let revision = self.tuning.ok_or(MidiError::IncompleteMessage)?.revision;
        if note_start.snapshot_revision != revision {
            return Err(MidiError::StaleRevision);
        }
        // NoteStart carries the sequence of the complete ExportEvent stream.
        // NoteEnd and expression events may intervene without another
        // NoteStart structure. Transport sequence recovery detects lost UMPs;
        // this field detects replay/reordering, not gaps between note attacks.
        if note_start.event_sequence <= self.last_event_sequence {
            self.refresh_required = true;
            return Err(MidiError::SequenceGap);
        }
        if self
            .pending
            .iter()
            .flatten()
            .any(|voice| voice.note_start.wire_voice_slot == note_start.wire_voice_slot)
            || self
                .active
                .iter()
                .flatten()
                .any(|voice| voice.wire_slot == note_start.wire_voice_slot)
        {
            return Err(MidiError::InvalidMessage);
        }
        let slot = self
            .pending
            .iter()
            .position(Option::is_none)
            .ok_or(MidiError::VoiceCapacityExhausted { max: V })?;
        self.pending[slot] = Some(PendingVoice { note_start });
        self.last_event_sequence = note_start.event_sequence;
        Ok(ReceiverCommit::NoteIdentityStaged)
    }

    fn apply_note_on(&mut self, message: DecodedMidi2ChannelVoice) -> Result<ReceiverCommit> {
        if message.attribute_type != 0x01 {
            return Err(MidiError::InvalidMessage);
        }
        let wire_slot = (message.data & 0xFFFF) as u16;
        let pending_index = self
            .pending
            .iter()
            .position(|entry| {
                entry.is_some_and(|pending| pending.note_start.wire_voice_slot == wire_slot)
            })
            .ok_or(MidiError::IncompleteMessage)?;
        let pending = self.pending[pending_index]
            .take()
            .expect("matched pending native voice");
        let projection = project_midi2(pending.note_start.lattice)?;
        if projection.note_number != message.note_number
            || projection.bank.channel() != message.channel
        {
            return Err(MidiError::InvalidMessage);
        }
        let active_index = self
            .active
            .iter()
            .position(Option::is_none)
            .ok_or(MidiError::VoiceCapacityExhausted { max: V })?;
        self.active[active_index] = Some(ReceivedVoice {
            wire_slot,
            channel: message.channel,
            note_number: message.note_number,
            lattice: pending.note_start.lattice,
            frequency_hz: pending.note_start.frequency_hz,
        });
        Ok(ReceiverCommit::NoteStarted)
    }

    fn apply_note_off(&mut self, message: DecodedMidi2ChannelVoice) -> Result<ReceiverCommit> {
        if message.attribute_type != 0x01 {
            return Err(MidiError::InvalidMessage);
        }
        let wire_slot = (message.data & 0xFFFF) as u16;
        let active_index = self
            .active
            .iter()
            .position(|entry| {
                entry.is_some_and(|voice| {
                    voice.wire_slot == wire_slot
                        && voice.channel == message.channel
                        && voice.note_number == message.note_number
                })
            })
            .ok_or(MidiError::UnmatchedNoteOff)?;
        self.active[active_index] = None;
        Ok(ReceiverCommit::NoteEnded)
    }
}
