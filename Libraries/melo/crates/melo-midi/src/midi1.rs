// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{project_midi1, MidiError, Result};
use melo_realtime_export::{ExpressionSnapshot, LatticePoint, SoundingPitch, VoiceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Midi1Message {
    bytes: [u8; 3],
    len: u8,
}

impl Midi1Message {
    const EMPTY: Self = Self {
        bytes: [0; 3],
        len: 0,
    };

    pub const fn channel(status: u8, channel: u8, data_1: u8, data_2: u8) -> Result<Self> {
        if channel > 15 || data_1 > 127 || data_2 > 127 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            bytes: [status | channel, data_1, data_2],
            len: 3,
        })
    }

    pub const fn channel_short(status: u8, channel: u8, data: u8) -> Result<Self> {
        if channel > 15 || data > 127 || !matches!(status, 0xC0 | 0xD0) {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            bytes: [status | channel, data, 0],
            len: 2,
        })
    }

    pub const fn bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len as usize).0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Midi1Batch<const N: usize> {
    messages: [Midi1Message; N],
    len: usize,
}

impl<const N: usize> Default for Midi1Batch<N> {
    fn default() -> Self {
        Self {
            messages: [Midi1Message::EMPTY; N],
            len: 0,
        }
    }
}

impl<const N: usize> Midi1Batch<N> {
    pub fn push(&mut self, message: Midi1Message) -> Result<()> {
        let slot = self
            .messages
            .get_mut(self.len)
            .ok_or(MidiError::QueueFull { max: N })?;
        *slot = message;
        self.len += 1;
        Ok(())
    }

    pub fn as_slice(&self) -> &[Midi1Message] {
        &self.messages[..self.len]
    }
}

pub(crate) fn velocity_7(strength: f32) -> Result<u8> {
    if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(MidiError::InvalidMessage);
    }
    let scaled = (strength * 127.0).round() as u8;
    Ok(if strength > 0.0 { scaled.max(1) } else { 0 })
}

pub(crate) fn absolute_midi_note(pitch: SoundingPitch) -> f64 {
    69.0 + 12.0 * (pitch.frequency_hz() / 440.0).log2()
}

/// The MIDI note nearest a sounding pitch, held to MIDI's seven-bit note
/// range, and the pitch's offset from that note in cents.
pub(crate) fn nearest_midi_note(pitch: SoundingPitch) -> (u8, f64) {
    let note = absolute_midi_note(pitch).round().clamp(0.0, 127.0) as u8;
    let note_hz = 440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0);
    (note, 1200.0 * (pitch.frequency_hz() / note_hz).log2())
}

fn pitch_bend_14(cents: f64, pitch_bend_range: u8) -> Result<u16> {
    if pitch_bend_range == 0 || !cents.is_finite() {
        return Err(MidiError::InvalidMessage);
    }
    let normalized = cents / (f64::from(pitch_bend_range) * 100.0);
    if !(-1.0..=1.0).contains(&normalized) {
        return Err(MidiError::NoteOutOfRange);
    }
    // Center-split scale, matching pitch_bend_32/native: 8192 steps below
    // center reach wire 0, 8191 above reach 16383.
    let scale = if normalized < 0.0 { 8192.0 } else { 8191.0 };
    Ok((8192.0 + normalized * scale).round().clamp(0.0, 16383.0) as u16)
}

pub(crate) fn pitch_bend_message(channel: u8, value: u16) -> Result<Midi1Message> {
    Midi1Message::channel(
        0xE0,
        channel,
        (value & 0x7F) as u8,
        ((value >> 7) & 0x7F) as u8,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasicMidi1Policy {
    PolyphonicQuantized,
    MonophonicResidualBend { pitch_bend_range: u8 },
}

/// The voices a monophonic encoder sounds at once.
const MONOPHONIC_VOICE_CAPACITY: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BasicMidi1Encoder<const V: usize = 32> {
    policy: BasicMidi1Policy,
    active: [Option<(VoiceId, u8)>; V],
}

impl<const V: usize> BasicMidi1Encoder<V> {
    pub const fn new(policy: BasicMidi1Policy) -> Result<Self> {
        if V == 0 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            policy,
            active: [None; V],
        })
    }

    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        lattice: LatticePoint,
        transpose: LatticePoint,
        pitch: SoundingPitch,
        strength: f32,
    ) -> Result<Midi1Batch<2>> {
        let projection = project_midi1(lattice, transpose)?;
        let mut batch = Midi1Batch::default();
        match self.policy {
            BasicMidi1Policy::PolyphonicQuantized => {}
            BasicMidi1Policy::MonophonicResidualBend { pitch_bend_range } => {
                if self.active.iter().flatten().count() >= MONOPHONIC_VOICE_CAPACITY {
                    return Err(MidiError::VoiceCapacityExhausted { max: MONOPHONIC_VOICE_CAPACITY });
                }
                let residual_cents =
                    (absolute_midi_note(pitch) - f64::from(projection.note_number)) * 100.0;
                batch.push(pitch_bend_message(
                    0,
                    pitch_bend_14(residual_cents, pitch_bend_range)?,
                )?)?;
            }
        }
        batch.push(Midi1Message::channel(
            0x90,
            0,
            projection.note_number,
            velocity_7(strength)?,
        )?)?;
        if self
            .active
            .iter()
            .flatten()
            .any(|(active_id, _)| *active_id == voice_id)
        {
            return Err(MidiError::InvalidMessage);
        }
        let slot = self
            .active
            .iter()
            .position(Option::is_none)
            .ok_or(MidiError::VoiceCapacityExhausted { max: V })?;
        self.active[slot] = Some((voice_id, projection.note_number));
        Ok(batch)
    }

    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<Midi1Batch<2>> {
        let slot = self
            .active
            .iter()
            .position(|entry| entry.is_some_and(|(active_id, _)| active_id == voice_id))
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let (_, note_number) = self.active[slot]
            .take()
            .expect("matched occupied basic MIDI voice");
        let mut batch = Midi1Batch::default();
        batch.push(Midi1Message::channel(0x80, 0, note_number, 0)?)?;
        if matches!(self.policy, BasicMidi1Policy::MonophonicResidualBend { .. }) {
            batch.push(pitch_bend_message(0, 8192)?)?;
        }
        Ok(batch)
    }
}

/// The per-voice expression pair every MPE surface emits together:
/// Blue Axis on CC74 and arousal as channel pressure.
pub(crate) fn append_expression<const N: usize>(
    batch: &mut Midi1Batch<N>,
    channel: u8,
    expression: ExpressionSnapshot,
) -> Result<()> {
    batch.push(Midi1Message::channel(
        0xB0,
        channel,
        74,
        normalized_bipolar_7(expression.blue_axis()),
    )?)?;
    batch.push(Midi1Message::channel_short(
        0xD0,
        channel,
        normalized_unipolar_7(expression.arousal().mul_add(0.5, 0.5)),
    )?)?;
    Ok(())
}

pub(crate) fn append_rpn<const N: usize>(
    batch: &mut Midi1Batch<N>,
    channel: u8,
    parameter_msb: u8,
    parameter_lsb: u8,
    data_msb: u8,
    data_lsb: u8,
) -> Result<()> {
    batch.push(Midi1Message::channel(0xB0, channel, 101, parameter_msb)?)?;
    batch.push(Midi1Message::channel(0xB0, channel, 100, parameter_lsb)?)?;
    batch.push(Midi1Message::channel(0xB0, channel, 6, data_msb)?)?;
    batch.push(Midi1Message::channel(0xB0, channel, 38, data_lsb)?)?;
    batch.push(Midi1Message::channel(0xB0, channel, 101, 127)?)?;
    batch.push(Midi1Message::channel(0xB0, channel, 100, 127)?)?;
    Ok(())
}

pub(crate) fn normalized_unipolar_7(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 127.0).round() as u8
}

fn normalized_bipolar_7(value: f32) -> u8 {
    normalized_unipolar_7(value.mul_add(0.5, 0.5))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MtsSingleNote {
    bytes: [u8; 12],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecodedMtsSingleNote {
    pub device_id: u8,
    pub tuning_program: u8,
    pub key: u8,
    pub midi_note_value: f64,
}

impl MtsSingleNote {
    pub fn encode(
        device_id: u8,
        tuning_program: u8,
        key: u8,
        pitch: SoundingPitch,
    ) -> Result<Self> {
        if device_id > 127 || tuning_program > 127 || key > 127 {
            return Err(MidiError::InvalidMessage);
        }
        let (coarse_note, fraction) = mts_pitch(pitch)?;
        Ok(Self {
            bytes: [
                0xF0,
                0x7F,
                device_id,
                0x08,
                0x02,
                tuning_program,
                0x01,
                key,
                coarse_note,
                ((fraction >> 7) & 0x7F) as u8,
                (fraction & 0x7F) as u8,
                0xF7,
            ],
        })
    }

    pub const fn bytes(&self) -> &[u8; 12] {
        &self.bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<DecodedMtsSingleNote> {
        if bytes.len() != 12
            || bytes[0] != 0xF0
            || bytes[1] != 0x7F
            || bytes[3..7] != [0x08, 0x02, bytes[5], 0x01]
            || bytes[11] != 0xF7
            || bytes[2..11].iter().any(|byte| byte & 0x80 != 0)
        {
            return Err(MidiError::InvalidMessage);
        }
        if bytes[8..=10] == [0x7F, 0x7F, 0x7F] {
            return Err(MidiError::InvalidMessage);
        }
        let fraction = u16::from(bytes[9]) << 7 | u16::from(bytes[10]);
        Ok(DecodedMtsSingleNote {
            device_id: bytes[2],
            tuning_program: bytes[5],
            key: bytes[7],
            midi_note_value: f64::from(bytes[8]) + f64::from(fraction) / 16384.0,
        })
    }
}

fn mts_pitch(pitch: SoundingPitch) -> Result<(u8, u16)> {
    let midi_note = absolute_midi_note(pitch);
    if !(0.0..128.0).contains(&midi_note) {
        return Err(MidiError::NoteOutOfRange);
    }
    let mut coarse_note = midi_note.floor() as u8;
    let mut fraction = ((midi_note - f64::from(coarse_note)) * 16384.0).round() as u32;
    if fraction == 16384 {
        coarse_note = coarse_note
            .checked_add(1)
            .filter(|value| *value <= 127)
            .ok_or(MidiError::NoteOutOfRange)?;
        fraction = 0;
    }
    Ok((coarse_note, fraction as u16))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MtsBulkDump {
    bytes: [u8; 408],
}

impl MtsBulkDump {
    pub fn encode(
        device_id: u8,
        tuning_program: u8,
        name: &[u8],
        pitches: &[SoundingPitch; 128],
    ) -> Result<Self> {
        if device_id > 127 || tuning_program > 127 || name.iter().any(|byte| byte & 0x80 != 0) {
            return Err(MidiError::InvalidMessage);
        }
        let mut bytes = [0_u8; 408];
        bytes[..6].copy_from_slice(&[0xF0, 0x7E, device_id, 0x08, 0x01, tuning_program]);
        let name_len = name.len().min(16);
        bytes[6..6 + name_len].copy_from_slice(&name[..name_len]);
        for (index, pitch) in pitches.iter().copied().enumerate() {
            let (coarse_note, fraction) = mts_pitch(pitch)?;
            let offset = 22 + index * 3;
            bytes[offset] = coarse_note;
            bytes[offset + 1] = ((fraction >> 7) & 0x7F) as u8;
            bytes[offset + 2] = (fraction & 0x7F) as u8;
        }
        bytes[406] = Self::checksum(tuning_program, &bytes);
        bytes[407] = 0xF7;
        Ok(Self { bytes })
    }

    pub const fn bytes(&self) -> &[u8; 408] {
        &self.bytes
    }

    pub fn validate(bytes: &[u8]) -> Result<()> {
        if bytes.len() != 408
            || bytes[0] != 0xF0
            || bytes[1] != 0x7E
            || bytes[3..5] != [0x08, 0x01]
            || bytes[407] != 0xF7
            || bytes[2..407].iter().any(|byte| byte & 0x80 != 0)
        {
            return Err(MidiError::InvalidMessage);
        }
        if Self::checksum(bytes[5], bytes) != bytes[406] {
            return Err(MidiError::IntegrityMismatch);
        }
        Ok(())
    }

    /// The MTS bulk-dump XOR integrity checksum: seeded from the SysEx
    /// header identity bytes and the tuning program, folded over the
    /// tuning payload at bytes 22..406, masked to seven bits.
    fn checksum(tuning_program: u8, bytes: &[u8]) -> u8 {
        let mut checksum = 0x7E ^ 0x08 ^ 0x01 ^ tuning_program;
        for byte in &bytes[22..406] {
            checksum ^= *byte;
        }
        checksum & 0x7F
    }
}

#[cfg(test)]
mod tests {
    use super::pitch_bend_14;

    #[test]
    fn pitch_bend_14_reaches_both_wire_endpoints() {
        assert_eq!(pitch_bend_14(-200.0, 2).unwrap(), 0);
        assert_eq!(pitch_bend_14(200.0, 2).unwrap(), 16383);
        assert_eq!(pitch_bend_14(0.0, 2).unwrap(), 8192);
    }
}
