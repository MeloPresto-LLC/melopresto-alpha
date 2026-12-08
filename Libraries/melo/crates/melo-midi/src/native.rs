// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::ump::{pitch_bend_32, velocity_16};
use crate::{
    midi2_note_off, midi2_note_on, midi2_per_note_pitch_bend, project_midi2, MidiError, Result,
    SysEx8Packets, UmpPacket,
};
use melo_realtime_export::{
    DtDefinition, DtSnapshot, DtTuning, ExpressionSnapshot, LatticePoint, SoundingPitch, VoiceId,
    NATIVE_SCHEMA_VERSION,
};

pub const MELO_FAMILY: u8 = 0x4A;

/// The most voices the native MIDI 2.0 link holds at once, on the sending
/// side (`NativeMidi2Encoder`) and on the receiving side
/// (`NativeMidi2ReferenceReceiver`). Each side keeps one slot per voice, so
/// the number bounds the memory it keeps; a note start beyond it is refused.
pub const NATIVE_VOICE_CAPACITY: usize = 64;

/// The most bytes of one native structure the reference receiver assembles
/// from SysEx8 (8-bit System Exclusive) packets. The largest structure, a
/// tuning update, is 91 bytes; a longer payload is refused.
pub const NATIVE_RECEIVER_PAYLOAD_CAPACITY: usize = 128;

/// The data bytes one SysEx8 packet carries (MIDI 2.0 Universal MIDI Packet,
/// message type 5).
const SYSEX8_PACKET_PAYLOAD_BYTES: usize = 13;

/// The most SysEx8 packets one session payload is sent in.
pub const SYSEX8_SESSION_PACKET_CAPACITY: usize = 4_096;

/// The most bytes of one session payload a receiver assembles: as many as
/// [`SYSEX8_SESSION_PACKET_CAPACITY`] packets carry.
pub const SYSEX8_SESSION_PAYLOAD_CAPACITY: usize =
    SYSEX8_SESSION_PACKET_CAPACITY * SYSEX8_PACKET_PAYLOAD_BYTES;
pub const DEVELOPMENT_RESEARCH_IDENTITY: u16 = 0x007D;
pub const FREE_PUBLIC_NONCOMMERCIAL_IDENTITY: u16 = 0x007C;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrganizationIdentity(u16);

impl OrganizationIdentity {
    pub const fn owned(value: u16) -> Result<Self> {
        if value == 0
            || value == DEVELOPMENT_RESEARCH_IDENTITY
            || value == FREE_PUBLIC_NONCOMMERCIAL_IDENTITY
        {
            return Err(MidiError::InvalidIdentity);
        }
        Ok(Self(value))
    }

    pub const fn development() -> Self {
        Self(DEVELOPMENT_RESEARCH_IDENTITY)
    }

    pub const fn value(self) -> u16 {
        self.0
    }

    pub const fn is_publishable(self) -> bool {
        self.0 != DEVELOPMENT_RESEARCH_IDENTITY
            && self.0 != FREE_PUBLIC_NONCOMMERCIAL_IDENTITY
            && self.0 != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum NativeStructureKind {
    TuningUpdate = 1,
    NoteStart = 2,
    ExpressionSnapshot = 3,
    Definition = 4,
}

impl TryFrom<u8> for NativeStructureKind {
    type Error = MidiError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::TuningUpdate),
            2 => Ok(Self::NoteStart),
            3 => Ok(Self::ExpressionSnapshot),
            4 => Ok(Self::Definition),
            _ => Err(MidiError::InvalidMessage),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeTuningUpdate {
    pub revision: u64,
    pub effective_sequence: u64,
    pub fingerprint: [u8; 32],
    pub tuning: DtTuning,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeNoteStart {
    pub wire_voice_slot: u16,
    pub event_sequence: u64,
    pub lattice: LatticePoint,
    pub snapshot_revision: u64,
    pub frequency_hz: f64,
    pub strength: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeExpressionUpdate {
    pub snapshot_revision: u64,
    pub expression: ExpressionSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NativeFastStructure {
    Tuning(NativeTuningUpdate),
    NoteStart(NativeNoteStart),
    Expression(NativeExpressionUpdate),
}

pub fn encode_native_tuning(
    identity: OrganizationIdentity,
    device: u8,
    group: u8,
    snapshot: &DtSnapshot,
) -> Result<SysEx8Packets<7>> {
    let mut payload = [0_u8; 91];
    encode_header(
        &mut payload,
        identity,
        device,
        NativeStructureKind::TuningUpdate,
    )?;
    let mut cursor = 7;
    put_u64(&mut payload, &mut cursor, snapshot.revision());
    put_u64(&mut payload, &mut cursor, snapshot.effective_sequence());
    put_bytes(&mut payload, &mut cursor, snapshot.fingerprint().sha256());
    let tuning = snapshot.tuning();
    put_u64(&mut payload, &mut cursor, tuning.period_cents().to_bits());
    put_u64(
        &mut payload,
        &mut cursor,
        tuning.generator_cents().to_bits(),
    );
    put_u64(
        &mut payload,
        &mut cursor,
        tuning.reference_tone_hz().to_bits(),
    );
    put_u32(&mut payload, &mut cursor, tuning.tone_diamond_x().to_bits());
    put_u32(&mut payload, &mut cursor, tuning.tone_diamond_y().to_bits());
    finish_crc(&mut payload, cursor);
    SysEx8Packets::encode(group, 0, &payload)
}

pub fn encode_native_note_start(
    identity: OrganizationIdentity,
    device: u8,
    group: u8,
    note_start: NativeNoteStart,
) -> Result<SysEx8Packets<4>> {
    if note_start.wire_voice_slot == 0
        || !note_start.frequency_hz.is_finite()
        || note_start.frequency_hz <= 0.0
        || !note_start.strength.is_finite()
        || !(0.0..=1.0).contains(&note_start.strength)
    {
        return Err(MidiError::InvalidMessage);
    }
    let mut payload = [0_u8; 49];
    encode_header(
        &mut payload,
        identity,
        device,
        NativeStructureKind::NoteStart,
    )?;
    let mut cursor = 7;
    put_u16(&mut payload, &mut cursor, note_start.wire_voice_slot);
    put_u64(&mut payload, &mut cursor, note_start.event_sequence);
    put_u32(&mut payload, &mut cursor, note_start.lattice.n_per() as u32);
    put_u32(&mut payload, &mut cursor, note_start.lattice.n_gen() as u32);
    put_u64(&mut payload, &mut cursor, note_start.snapshot_revision);
    put_u64(&mut payload, &mut cursor, note_start.frequency_hz.to_bits());
    put_u32(&mut payload, &mut cursor, note_start.strength.to_bits());
    finish_crc(&mut payload, cursor);
    SysEx8Packets::encode(group, 0, &payload)
}

pub fn encode_native_expression(
    identity: OrganizationIdentity,
    device: u8,
    group: u8,
    update: NativeExpressionUpdate,
) -> Result<SysEx8Packets<3>> {
    let mut payload = [0_u8; 35];
    encode_header(
        &mut payload,
        identity,
        device,
        NativeStructureKind::ExpressionSnapshot,
    )?;
    let mut cursor = 7;
    put_u64(&mut payload, &mut cursor, update.snapshot_revision);
    for value in [
        update.expression.arousal(),
        update.expression.blue_axis(),
        update.expression.motion_vibrato_intensity(),
        update.expression.tremolo_intensity(),
    ] {
        put_u32(&mut payload, &mut cursor, value.to_bits());
    }
    finish_crc(&mut payload, cursor);
    SysEx8Packets::encode(group, 0, &payload)
}

fn encode_header(
    payload: &mut [u8],
    identity: OrganizationIdentity,
    device: u8,
    kind: NativeStructureKind,
) -> Result<()> {
    if device > 127 || payload.len() < 11 {
        return Err(MidiError::InvalidMessage);
    }
    payload[..2].copy_from_slice(&identity.value().to_be_bytes());
    payload[2] = device;
    payload[3] = MELO_FAMILY;
    payload[4] = kind as u8;
    payload[5..7].copy_from_slice(&NATIVE_SCHEMA_VERSION.to_be_bytes());
    Ok(())
}

pub fn decode_native_fast(
    expected_identity: OrganizationIdentity,
    expected_device: u8,
    payload: &[u8],
) -> Result<NativeFastStructure> {
    let kind = validate_header(expected_identity, expected_device, payload)?;
    match kind {
        NativeStructureKind::TuningUpdate => {
            decode_tuning(payload).map(NativeFastStructure::Tuning)
        }
        NativeStructureKind::NoteStart => {
            decode_note_start(payload).map(NativeFastStructure::NoteStart)
        }
        NativeStructureKind::ExpressionSnapshot => {
            decode_expression(payload).map(NativeFastStructure::Expression)
        }
        NativeStructureKind::Definition => Err(MidiError::InvalidMessage),
    }
}

fn validate_header(
    expected_identity: OrganizationIdentity,
    expected_device: u8,
    payload: &[u8],
) -> Result<NativeStructureKind> {
    if expected_device > 127
        || payload.len() < 11
        || payload[2] > 127
        || u16::from_be_bytes([payload[0], payload[1]]) != expected_identity.value()
        || payload[2] != expected_device
        || payload[3] != MELO_FAMILY
    {
        return Err(MidiError::InvalidIdentity);
    }
    if u16::from_be_bytes([payload[5], payload[6]]) != NATIVE_SCHEMA_VERSION {
        return Err(MidiError::InvalidMessage);
    }
    let transmitted = u32::from_be_bytes(
        payload[payload.len() - 4..]
            .try_into()
            .map_err(|_| MidiError::IncompleteMessage)?,
    );
    if crc32_iso_hdlc(&payload[..payload.len() - 4]) != transmitted {
        return Err(MidiError::IntegrityMismatch);
    }
    NativeStructureKind::try_from(payload[4])
}

fn decode_tuning(payload: &[u8]) -> Result<NativeTuningUpdate> {
    if payload.len() != 91 {
        return Err(MidiError::IncompleteMessage);
    }
    let mut cursor = 7;
    let revision = take_u64(payload, &mut cursor)?;
    let effective_sequence = take_u64(payload, &mut cursor)?;
    let mut fingerprint = [0_u8; 32];
    take_bytes(payload, &mut cursor, &mut fingerprint)?;
    let tuning = DtTuning::new(
        f64::from_bits(take_u64(payload, &mut cursor)?),
        f64::from_bits(take_u64(payload, &mut cursor)?),
        f64::from_bits(take_u64(payload, &mut cursor)?),
        f32::from_bits(take_u32(payload, &mut cursor)?),
        f32::from_bits(take_u32(payload, &mut cursor)?),
    )
    .map_err(|_| MidiError::InvalidMessage)?;
    if revision == 0 {
        return Err(MidiError::InvalidMessage);
    }
    Ok(NativeTuningUpdate {
        revision,
        effective_sequence,
        fingerprint,
        tuning,
    })
}

fn decode_note_start(payload: &[u8]) -> Result<NativeNoteStart> {
    if payload.len() != 49 {
        return Err(MidiError::IncompleteMessage);
    }
    let mut cursor = 7;
    let wire_voice_slot = take_u16(payload, &mut cursor)?;
    let event_sequence = take_u64(payload, &mut cursor)?;
    let n_per = take_u32(payload, &mut cursor)? as i32;
    let n_gen = take_u32(payload, &mut cursor)? as i32;
    let snapshot_revision = take_u64(payload, &mut cursor)?;
    let frequency_hz = f64::from_bits(take_u64(payload, &mut cursor)?);
    let strength = f32::from_bits(take_u32(payload, &mut cursor)?);
    if wire_voice_slot == 0
        || !frequency_hz.is_finite()
        || frequency_hz <= 0.0
        || !strength.is_finite()
        || !(0.0..=1.0).contains(&strength)
    {
        return Err(MidiError::InvalidMessage);
    }
    Ok(NativeNoteStart {
        wire_voice_slot,
        event_sequence,
        lattice: LatticePoint::new(n_per, n_gen),
        snapshot_revision,
        frequency_hz,
        strength,
    })
}

fn decode_expression(payload: &[u8]) -> Result<NativeExpressionUpdate> {
    if payload.len() != 35 {
        return Err(MidiError::IncompleteMessage);
    }
    let mut cursor = 7;
    let snapshot_revision = take_u64(payload, &mut cursor)?;
    let expression = ExpressionSnapshot::new(
        f32::from_bits(take_u32(payload, &mut cursor)?),
        f32::from_bits(take_u32(payload, &mut cursor)?),
        f32::from_bits(take_u32(payload, &mut cursor)?),
        f32::from_bits(take_u32(payload, &mut cursor)?),
    )
    .map_err(|_| MidiError::InvalidMessage)?;
    Ok(NativeExpressionUpdate {
        snapshot_revision,
        expression,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyExchangeDefinition {
    bytes: Vec<u8>,
}

impl PropertyExchangeDefinition {
    pub fn encode(
        identity: OrganizationIdentity,
        device: u8,
        definition: &DtDefinition,
    ) -> Result<Self> {
        if device > 127 {
            return Err(MidiError::InvalidMessage);
        }
        let mut bytes = Vec::with_capacity(256);
        bytes.extend_from_slice(&identity.value().to_be_bytes());
        bytes.push(device);
        bytes.push(MELO_FAMILY);
        bytes.push(NativeStructureKind::Definition as u8);
        bytes.extend_from_slice(&NATIVE_SCHEMA_VERSION.to_be_bytes());
        bytes.extend_from_slice(definition.fingerprint().sha256());
        push_string(&mut bytes, definition.informative_name())?;
        bytes.extend_from_slice(&definition.prime_basis());
        push_monzo(&mut bytes, definition.period_monzo());
        push_monzo(&mut bytes, definition.generator_monzo());
        push_monzos(&mut bytes, definition.comma_monzos())?;
        push_monzos(&mut bytes, definition.subgroup_basis_monzos())?;
        push_string(&mut bytes, definition.canonical_mapping())?;
        bytes.push(definition.prime_limit());
        let crc = crc32_iso_hdlc(&bytes);
        bytes.extend_from_slice(&crc.to_be_bytes());
        Ok(Self { bytes })
    }

    pub fn decode(
        expected_identity: OrganizationIdentity,
        expected_device: u8,
        bytes: &[u8],
    ) -> Result<DtDefinition> {
        if validate_header(expected_identity, expected_device, bytes)?
            != NativeStructureKind::Definition
        {
            return Err(MidiError::InvalidMessage);
        }
        let mut cursor = 7;
        let mut transmitted_fingerprint = [0_u8; 32];
        take_bytes(bytes, &mut cursor, &mut transmitted_fingerprint)?;
        let name = take_string(bytes, &mut cursor)?;
        let mut prime_basis = [0_u8; 5];
        take_bytes(bytes, &mut cursor, &mut prime_basis)?;
        let period = take_monzo(bytes, &mut cursor)?;
        let generator = take_monzo(bytes, &mut cursor)?;
        let commas = take_monzos(bytes, &mut cursor)?;
        let subgroup = take_monzos(bytes, &mut cursor)?;
        let mapping = take_string(bytes, &mut cursor)?;
        let prime_limit = *bytes.get(cursor).ok_or(MidiError::IncompleteMessage)?;
        cursor += 1;
        if cursor + 4 != bytes.len() {
            return Err(MidiError::InvalidMessage);
        }
        let definition = DtDefinition::new(
            name,
            prime_basis,
            period,
            generator,
            commas,
            subgroup,
            mapping,
            prime_limit,
        )
        .map_err(|_| MidiError::InvalidMessage)?;
        if definition.fingerprint().sha256() != &transmitted_fingerprint {
            return Err(MidiError::IntegrityMismatch);
        }
        Ok(definition)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NativeVoice {
    voice_id: VoiceId,
    wire_slot: u16,
    channel: u8,
    note_number: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeMidi2Encoder<const V: usize> {
    voices: [Option<NativeVoice>; V],
    identity: OrganizationIdentity,
    device: u8,
    group: u8,
    pitch_bend_range: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeNoteOnBundle {
    pub identity: SysEx8Packets<4>,
    pub pitch: UmpPacket,
    pub note_on: UmpPacket,
}

impl NativeNoteOnBundle {
    pub const fn channel_voice_packets(self) -> [UmpPacket; 2] {
        [self.note_on, self.pitch]
    }
}

impl<const V: usize> NativeMidi2Encoder<V> {
    pub const fn production(
        identity: Option<OrganizationIdentity>,
        device: u8,
        group: u8,
        pitch_bend_range: u8,
    ) -> Result<Self> {
        let Some(identity) = identity else {
            return Err(MidiError::OrganizationIdentityMissing);
        };
        if !identity.is_publishable() {
            return Err(MidiError::OrganizationIdentityMissing);
        }
        Self::new(identity, device, group, pitch_bend_range)
    }

    pub const fn development(device: u8, group: u8, pitch_bend_range: u8) -> Result<Self> {
        Self::new(
            OrganizationIdentity::development(),
            device,
            group,
            pitch_bend_range,
        )
    }

    const fn new(
        identity: OrganizationIdentity,
        device: u8,
        group: u8,
        pitch_bend_range: u8,
    ) -> Result<Self> {
        if V == 0 || V > u16::MAX as usize || device > 127 || group > 15 || pitch_bend_range == 0 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            voices: [None; V],
            identity,
            device,
            group,
            pitch_bend_range,
        })
    }

    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        event_sequence: u64,
        lattice: LatticePoint,
        pitch: SoundingPitch,
        strength: f32,
        snapshot_revision: u64,
    ) -> Result<NativeNoteOnBundle> {
        if self
            .voices
            .iter()
            .flatten()
            .any(|voice| voice.voice_id == voice_id)
        {
            return Err(MidiError::InvalidMessage);
        }
        let slot_index = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(MidiError::VoiceCapacityExhausted { max: V })?;
        let wire_slot =
            u16::try_from(slot_index + 1).map_err(|_| MidiError::VoiceCapacityExhausted { max: V })?;
        let projection = project_midi2(lattice)?;
        let residual_cents =
            (crate::midi1::absolute_midi_note(pitch) - f64::from(projection.note_number)) * 100.0;
        let bend = pitch_bend_32(residual_cents, self.pitch_bend_range)?;
        let identity = encode_native_note_start(
            self.identity,
            self.device,
            self.group,
            NativeNoteStart {
                wire_voice_slot: wire_slot,
                event_sequence,
                lattice,
                snapshot_revision,
                frequency_hz: pitch.frequency_hz(),
                strength,
            },
        )?;
        let pitch_message = midi2_per_note_pitch_bend(
            self.group,
            projection.bank.channel(),
            projection.note_number,
            bend,
        )?;
        let note_on = midi2_note_on(
            self.group,
            projection.bank.channel(),
            projection.note_number,
            velocity_16(strength)?,
            0x01,
            wire_slot,
        )?;
        self.voices[slot_index] = Some(NativeVoice {
            voice_id,
            wire_slot,
            channel: projection.bank.channel(),
            note_number: projection.note_number,
        });
        Ok(NativeNoteOnBundle {
            identity,
            pitch: pitch_message,
            note_on,
        })
    }

    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<UmpPacket> {
        let slot = self
            .voices
            .iter()
            .position(|entry| entry.is_some_and(|voice| voice.voice_id == voice_id))
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let voice = self.voices[slot]
            .take()
            .expect("matched occupied native voice slot");
        midi2_note_off(
            self.group,
            voice.channel,
            voice.note_number,
            0,
            0x01,
            voice.wire_slot,
        )
    }
}

fn finish_crc(payload: &mut [u8], cursor: usize) {
    let crc = crc32_iso_hdlc(&payload[..cursor]);
    payload[cursor..cursor + 4].copy_from_slice(&crc.to_be_bytes());
}

pub fn crc32_iso_hdlc(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0_u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn put_bytes(target: &mut [u8], cursor: &mut usize, bytes: &[u8]) {
    target[*cursor..*cursor + bytes.len()].copy_from_slice(bytes);
    *cursor += bytes.len();
}

fn put_u16(target: &mut [u8], cursor: &mut usize, value: u16) {
    put_bytes(target, cursor, &value.to_be_bytes());
}

fn put_u32(target: &mut [u8], cursor: &mut usize, value: u32) {
    put_bytes(target, cursor, &value.to_be_bytes());
}

fn put_u64(target: &mut [u8], cursor: &mut usize, value: u64) {
    put_bytes(target, cursor, &value.to_be_bytes());
}

fn take_bytes(source: &[u8], cursor: &mut usize, target: &mut [u8]) -> Result<()> {
    let end = cursor
        .checked_add(target.len())
        .ok_or(MidiError::IncompleteMessage)?;
    let bytes = source
        .get(*cursor..end)
        .ok_or(MidiError::IncompleteMessage)?;
    target.copy_from_slice(bytes);
    *cursor = end;
    Ok(())
}

fn take_u16(source: &[u8], cursor: &mut usize) -> Result<u16> {
    let mut bytes = [0_u8; 2];
    take_bytes(source, cursor, &mut bytes)?;
    Ok(u16::from_be_bytes(bytes))
}

fn take_u32(source: &[u8], cursor: &mut usize) -> Result<u32> {
    let mut bytes = [0_u8; 4];
    take_bytes(source, cursor, &mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn take_u64(source: &[u8], cursor: &mut usize) -> Result<u64> {
    let mut bytes = [0_u8; 8];
    take_bytes(source, cursor, &mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn push_string(target: &mut Vec<u8>, value: &str) -> Result<()> {
    let len = u16::try_from(value.len()).map_err(|_| MidiError::InvalidMessage)?;
    target.extend_from_slice(&len.to_be_bytes());
    target.extend_from_slice(value.as_bytes());
    Ok(())
}

fn take_string(source: &[u8], cursor: &mut usize) -> Result<String> {
    let len = usize::from(take_u16(source, cursor)?);
    let end = cursor
        .checked_add(len)
        .ok_or(MidiError::IncompleteMessage)?;
    let bytes = source
        .get(*cursor..end)
        .ok_or(MidiError::IncompleteMessage)?;
    *cursor = end;
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| MidiError::InvalidMessage)
}

fn push_monzo(target: &mut Vec<u8>, monzo: [i32; 5]) {
    for value in monzo {
        target.extend_from_slice(&value.to_be_bytes());
    }
}

fn take_monzo(source: &[u8], cursor: &mut usize) -> Result<[i32; 5]> {
    let mut monzo = [0_i32; 5];
    for value in &mut monzo {
        *value = take_u32(source, cursor)? as i32;
    }
    Ok(monzo)
}

fn push_monzos(target: &mut Vec<u8>, monzos: &[[i32; 5]]) -> Result<()> {
    let count = u16::try_from(monzos.len()).map_err(|_| MidiError::InvalidMessage)?;
    target.extend_from_slice(&count.to_be_bytes());
    for monzo in monzos {
        push_monzo(target, *monzo);
    }
    Ok(())
}

fn take_monzos(source: &[u8], cursor: &mut usize) -> Result<Vec<[i32; 5]>> {
    let count = usize::from(take_u16(source, cursor)?);
    if count > 4096 {
        return Err(MidiError::InvalidMessage);
    }
    let mut monzos = Vec::with_capacity(count);
    for _ in 0..count {
        monzos.push(take_monzo(source, cursor)?);
    }
    Ok(monzos)
}
