// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{MidiError, Result};
use melo_realtime_export::{ExpressionSnapshot, SoundingPitch, VoiceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UmpPacket {
    words: [u32; 4],
    word_count: u8,
}

impl UmpPacket {
    pub const EMPTY: Self = Self {
        words: [0; 4],
        word_count: 0,
    };

    pub const fn new32(word_0: u32) -> Self {
        Self {
            words: [word_0, 0, 0, 0],
            word_count: 1,
        }
    }

    pub const fn new64(word_0: u32, word_1: u32) -> Self {
        Self {
            words: [word_0, word_1, 0, 0],
            word_count: 2,
        }
    }

    pub const fn new128(words: [u32; 4]) -> Self {
        Self {
            words,
            word_count: 4,
        }
    }

    pub const fn words(&self) -> &[u32] {
        self.words.split_at(self.word_count as usize).0
    }

    pub const fn all_words(self) -> [u32; 4] {
        self.words
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UmpBatch<const N: usize> {
    packets: [UmpPacket; N],
    len: usize,
}

impl<const N: usize> Default for UmpBatch<N> {
    fn default() -> Self {
        Self {
            packets: [UmpPacket::EMPTY; N],
            len: 0,
        }
    }
}

impl<const N: usize> UmpBatch<N> {
    pub fn push(&mut self, packet: UmpPacket) -> Result<()> {
        let slot = self.packets.get_mut(self.len).ok_or(MidiError::QueueFull { max: N })?;
        *slot = packet;
        self.len += 1;
        Ok(())
    }

    pub fn as_slice(&self) -> &[UmpPacket] {
        &self.packets[..self.len]
    }
}

/// One MIDI 1.0 channel voice message as a UMP (Universal MIDI Packet): UMP
/// message type 2, a single word that holds the group, the status byte and
/// the two data bytes. A message with one data byte (program change, channel
/// pressure) leaves the last byte zero. `message` is one whole message that
/// begins with its status byte; a system message, a missing status byte, a
/// wrong length and a data byte above 127 are refused.
pub fn midi1_channel_voice_ump(group: u8, message: &[u8]) -> Result<UmpPacket> {
    let Some((&status, data)) = message.split_first() else {
        return Err(MidiError::InvalidMessage);
    };
    let data_bytes = match status & 0xF0 {
        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 2,
        0xC0 | 0xD0 => 1,
        _ => return Err(MidiError::InvalidMessage),
    };
    if group > 15 || data.len() != data_bytes || data.iter().any(|byte| *byte > 127) {
        return Err(MidiError::InvalidMessage);
    }
    let second = if data_bytes == 2 { data[1] } else { 0 };
    Ok(UmpPacket::new32(
        0x2000_0000 | u32::from(group) << 24 | u32::from(status) << 16 | u32::from(data[0]) << 8 | u32::from(second),
    ))
}

/// A JR (Jitter Reduction) Timestamp as a UMP (Universal MIDI Packet): the
/// utility message of message type 0 and status 2, a single word whose low
/// sixteen bits are `ticks`, in units of 1/31250 second. A UMP stream that
/// carries no time of its own places the packets that follow by it.
pub const fn jr_timestamp_ump(ticks: u16) -> UmpPacket {
    UmpPacket::new32(0x0020_0000 | ticks as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Midi2ChannelVoiceKind {
    NoteOff,
    NoteOn,
    PerNoteAssignableController,
    PerNotePitchBend,
    PolyPressure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedMidi2ChannelVoice {
    pub kind: Midi2ChannelVoiceKind,
    pub group: u8,
    pub channel: u8,
    pub note_number: u8,
    pub attribute_type: u8,
    pub data: u32,
}

pub fn midi2_note_on(
    group: u8,
    channel: u8,
    note_number: u8,
    velocity: u16,
    attribute_type: u8,
    attribute_data: u16,
) -> Result<UmpPacket> {
    midi2_note(
        0x9,
        group,
        channel,
        note_number,
        velocity,
        attribute_type,
        attribute_data,
    )
}

pub fn midi2_note_off(
    group: u8,
    channel: u8,
    note_number: u8,
    velocity: u16,
    attribute_type: u8,
    attribute_data: u16,
) -> Result<UmpPacket> {
    midi2_note(
        0x8,
        group,
        channel,
        note_number,
        velocity,
        attribute_type,
        attribute_data,
    )
}

fn midi2_note(
    status: u8,
    group: u8,
    channel: u8,
    note_number: u8,
    velocity: u16,
    attribute_type: u8,
    attribute_data: u16,
) -> Result<UmpPacket> {
    if group > 15 || channel > 15 || note_number > 127 {
        return Err(MidiError::InvalidMessage);
    }
    let word_0 = 0x4000_0000
        | u32::from(group) << 24
        | u32::from(status) << 20
        | u32::from(channel) << 16
        | u32::from(note_number) << 8
        | u32::from(attribute_type);
    let word_1 = u32::from(velocity) << 16 | u32::from(attribute_data);
    Ok(UmpPacket::new64(word_0, word_1))
}

pub fn midi2_per_note_pitch_bend(
    group: u8,
    channel: u8,
    note_number: u8,
    value: u32,
) -> Result<UmpPacket> {
    if group > 15 || channel > 15 || note_number > 127 {
        return Err(MidiError::InvalidMessage);
    }
    let word_0 = 0x4000_0000
        | u32::from(group) << 24
        | 0x6 << 20
        | u32::from(channel) << 16
        | u32::from(note_number) << 8;
    Ok(UmpPacket::new64(word_0, value))
}

pub fn midi2_poly_pressure(
    group: u8,
    channel: u8,
    note_number: u8,
    value: u32,
) -> Result<UmpPacket> {
    midi2_per_note_value(0xA, group, channel, note_number, 0, value)
}

pub fn midi2_per_note_assignable_controller(
    group: u8,
    channel: u8,
    note_number: u8,
    controller: u8,
    value: u32,
) -> Result<UmpPacket> {
    midi2_per_note_value(0x1, group, channel, note_number, controller, value)
}

fn midi2_per_note_value(
    status: u8,
    group: u8,
    channel: u8,
    note_number: u8,
    index: u8,
    value: u32,
) -> Result<UmpPacket> {
    if group > 15 || channel > 15 || note_number > 127 {
        return Err(MidiError::InvalidMessage);
    }
    let word_0 = 0x4000_0000
        | u32::from(group) << 24
        | u32::from(status) << 20
        | u32::from(channel) << 16
        | u32::from(note_number) << 8
        | u32::from(index);
    Ok(UmpPacket::new64(word_0, value))
}

pub fn decode_midi2_channel_voice(packet: UmpPacket) -> Result<DecodedMidi2ChannelVoice> {
    if packet.word_count != 2 || packet.words[0] >> 28 != 0x4 {
        return Err(MidiError::InvalidMessage);
    }
    let status = ((packet.words[0] >> 20) & 0xF) as u8;
    let kind = match status {
        0x1 => Midi2ChannelVoiceKind::PerNoteAssignableController,
        0x8 => Midi2ChannelVoiceKind::NoteOff,
        0x9 => Midi2ChannelVoiceKind::NoteOn,
        0xA => Midi2ChannelVoiceKind::PolyPressure,
        0x6 => Midi2ChannelVoiceKind::PerNotePitchBend,
        _ => return Err(MidiError::InvalidMessage),
    };
    Ok(DecodedMidi2ChannelVoice {
        kind,
        group: ((packet.words[0] >> 24) & 0xF) as u8,
        channel: ((packet.words[0] >> 16) & 0xF) as u8,
        note_number: ((packet.words[0] >> 8) & 0x7F) as u8,
        attribute_type: (packet.words[0] & 0xFF) as u8,
        data: packet.words[1],
    })
}

pub(crate) fn velocity_16(strength: f32) -> Result<u16> {
    if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(MidiError::InvalidMessage);
    }
    let scaled = (strength * 65535.0).round() as u16;
    Ok(if strength > 0.0 { scaled.max(1) } else { 0 })
}

pub(crate) fn pitch_bend_32(cents: f64, pitch_bend_range: u8) -> Result<u32> {
    if !cents.is_finite() || pitch_bend_range == 0 {
        return Err(MidiError::InvalidMessage);
    }
    let normalized = cents / (f64::from(pitch_bend_range) * 100.0);
    if !(-1.0..=1.0).contains(&normalized) {
        return Err(MidiError::NoteOutOfRange);
    }
    let center = 2_147_483_648.0;
    let scale = if normalized < 0.0 {
        center
    } else {
        2_147_483_647.0
    };
    Ok((center + normalized * scale)
        .round()
        .clamp(0.0, 4_294_967_295.0) as u32)
}

fn bipolar_to_unipolar_32(value: f32) -> u32 {
    let unipolar = f64::from(value.mul_add(0.5, 0.5));
    (unipolar * f64::from(u32::MAX)).round() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LegacyMidi2Voice {
    voice_id: VoiceId,
    channel: u8,
    note_number: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyMidi2Encoder<const V: usize> {
    voices: [Option<LegacyMidi2Voice>; V],
    group: u8,
    pitch_bend_range: u8,
}

impl<const V: usize> LegacyMidi2Encoder<V> {
    pub const fn new(group: u8, pitch_bend_range: u8) -> Result<Self> {
        if V == 0 || group > 15 || pitch_bend_range == 0 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            voices: [None; V],
            group,
            pitch_bend_range,
        })
    }

    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        pitch: SoundingPitch,
        strength: f32,
    ) -> Result<UmpBatch<2>> {
        if self
            .voices
            .iter()
            .flatten()
            .any(|voice| voice.voice_id == voice_id)
        {
            return Err(MidiError::InvalidMessage);
        }
        let slot = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(MidiError::VoiceCapacityExhausted { max: V })?;
        let (note_number, cents_from_note) = crate::midi1::nearest_midi_note(pitch);
        let channel = first_free_note_channel(&self.voices, note_number)
            .ok_or(MidiError::VoiceCapacityExhausted { max: usize::from(CHANNELS_PER_GROUP) })?;
        let mut batch = UmpBatch::default();
        batch.push(midi2_note_on(
            self.group,
            channel,
            note_number,
            velocity_16(strength)?,
            0,
            0,
        )?)?;
        batch.push(midi2_per_note_pitch_bend(
            self.group,
            channel,
            note_number,
            pitch_bend_32(cents_from_note, self.pitch_bend_range)?,
        )?)?;
        self.voices[slot] = Some(LegacyMidi2Voice {
            voice_id,
            channel,
            note_number,
        });
        Ok(batch)
    }

    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<UmpPacket> {
        let slot = self
            .voices
            .iter()
            .position(|entry| entry.is_some_and(|voice| voice.voice_id == voice_id))
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let voice = self.voices[slot]
            .take()
            .expect("matched occupied MIDI 2 voice slot");
        midi2_note_off(self.group, voice.channel, voice.note_number, 0, 0, 0)
    }

    pub fn expression_update(
        &self,
        voice_id: VoiceId,
        expression: ExpressionSnapshot,
    ) -> Result<UmpBatch<2>> {
        let voice = self
            .voices
            .iter()
            .flatten()
            .find(|voice| voice.voice_id == voice_id)
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let mut batch = UmpBatch::default();
        batch.push(midi2_poly_pressure(
            self.group,
            voice.channel,
            voice.note_number,
            bipolar_to_unipolar_32(expression.arousal()),
        )?)?;
        batch.push(midi2_per_note_assignable_controller(
            self.group,
            voice.channel,
            voice.note_number,
            74,
            bipolar_to_unipolar_32(expression.blue_axis()),
        )?)?;
        Ok(batch)
    }
}

/// The channels of one MIDI 2.0 group: one note number sounds on at most
/// this many voices of a group at once, one per channel.
const CHANNELS_PER_GROUP: u8 = 16;

fn first_free_note_channel<const V: usize>(
    voices: &[Option<LegacyMidi2Voice>; V],
    note_number: u8,
) -> Option<u8> {
    (0..CHANNELS_PER_GROUP).find(|channel| {
        !voices
            .iter()
            .flatten()
            .any(|voice| voice.channel == *channel && voice.note_number == note_number)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysEx8Packets<const N: usize> {
    packets: [UmpPacket; N],
    len: usize,
}

impl<const N: usize> SysEx8Packets<N> {
    pub fn encode(group: u8, stream_id: u8, payload: &[u8]) -> Result<Self> {
        if group > 15 || payload.is_empty() || payload.len().div_ceil(13) > N {
            return Err(MidiError::QueueFull { max: N });
        }
        let mut packets = [UmpPacket::EMPTY; N];
        let chunks = payload.len().div_ceil(13);
        for (index, chunk) in payload.chunks(13).enumerate() {
            let status = if chunks == 1 {
                0
            } else if index == 0 {
                1
            } else if index + 1 == chunks {
                3
            } else {
                2
            };
            let byte_count = chunk.len() + 1;
            let mut bytes = [0_u8; 16];
            bytes[0] = 0x50 | group;
            bytes[1] =
                (status << 4) | u8::try_from(byte_count).map_err(|_| MidiError::InvalidMessage)?;
            bytes[2] = stream_id;
            bytes[3..3 + chunk.len()].copy_from_slice(chunk);
            packets[index] = UmpPacket::new128([
                u32::from_be_bytes(bytes[0..4].try_into().expect("four bytes")),
                u32::from_be_bytes(bytes[4..8].try_into().expect("four bytes")),
                u32::from_be_bytes(bytes[8..12].try_into().expect("four bytes")),
                u32::from_be_bytes(bytes[12..16].try_into().expect("four bytes")),
            ]);
        }
        Ok(Self {
            packets,
            len: chunks,
        })
    }

    pub fn as_slice(&self) -> &[UmpPacket] {
        &self.packets[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysEx8Fragment {
    pub status: u8,
    pub stream_id: u8,
    pub bytes: [u8; 13],
    pub len: usize,
}

pub fn decode_sysex8_packet(packet: UmpPacket) -> Result<SysEx8Fragment> {
    if packet.word_count != 4 || packet.words[0] >> 28 != 0x5 {
        return Err(MidiError::InvalidMessage);
    }
    let mut raw = [0_u8; 16];
    for (index, word) in packet.words.into_iter().enumerate() {
        raw[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    let status = raw[1] >> 4;
    let byte_count = usize::from(raw[1] & 0x0F);
    if status > 3 || !(2..=14).contains(&byte_count) {
        return Err(MidiError::InvalidMessage);
    }
    let len = byte_count - 1;
    let mut bytes = [0_u8; 13];
    bytes[..len].copy_from_slice(&raw[3..3 + len]);
    if raw[3 + len..].iter().any(|byte| *byte != 0) {
        return Err(MidiError::InvalidMessage);
    }
    Ok(SysEx8Fragment {
        status,
        stream_id: raw[2],
        bytes,
        len,
    })
}

/// MIDI 2.0 Registered Per-Note Controller 3: absolute pitch in unsigned 7.25.
/// `pitch` is a MIDI pitch number, not a Kernel tuning coordinate.
pub fn midi2_absolute_pitch_value(pitch: f64) -> Result<u32> {
    if !pitch.is_finite() || !(0.0..128.0).contains(&pitch) {
        return Err(MidiError::NoteOutOfRange);
    }
    Ok((pitch * 33_554_432.0).round().min(f64::from(u32::MAX)) as u32)
}

pub fn midi2_registered_pitch(group: u8, channel: u8, note: u8, value: u32) -> Result<UmpPacket> {
    midi2_per_note_value(0, group, channel, note, 3, value)
}

/// A channel-wide 32-bit control value. Controller 128 denotes channel pressure.
pub fn midi2_channel_control(group: u8, channel: u8, controller: u16, value: u32) -> Result<UmpPacket> {
    if controller > 128 { return Err(MidiError::InvalidMessage); }
    midi2_per_note_value(if controller == 128 { 0xD } else { 0xB }, group, channel,
        if controller == 128 { 0 } else { controller as u8 }, 0, value)
}
