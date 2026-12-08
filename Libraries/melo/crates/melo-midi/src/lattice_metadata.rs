// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Per-note identity, independent of sound controls. Private research SysEx7
//! namespace (0x7D); this identity must not be used for public distribution.
//! UMP, VST3 DataEvent and CLAP MIDI_SYSEX carry the same complete payload.
use crate::{MidiError, Result};

const PREFIX: &[u8; 14] = b"\xf0\x7dMeloPrestoL\x01";
pub const LATTICE_METADATA_BYTES: usize = 49;

/// Applied to the immediately preceding note-on at this wire address.
/// The source voice and sequence distinguish reuse; the following note-off
/// ends the association. Coordinates are signed integers, never pitch values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatticeMetadata {
    pub group: u8,
    pub channel: u8,
    pub key: u8,
    pub voice: u64,
    pub sequence: u64,
    pub n_per: i32,
    pub n_gen: i32,
}

fn put(bytes: &mut Vec<u8>, mut value: u64, count: usize) {
    for _ in 0..count {
        bytes.push((value & 127) as u8);
        value >>= 7;
    }
}
fn get(bytes: &[u8], bits: u32) -> Result<u64> {
    let mut value = 0u64;
    for (i, byte) in bytes.iter().enumerate() {
        let shift = i as u32 * 7;
        if u64::from(*byte) > (u64::MAX >> (64 - (bits - shift).min(7))) {
            return Err(MidiError::InvalidMessage);
        }
        value |= u64::from(*byte) << shift;
    }
    Ok(value)
}
impl LatticeMetadata {
    fn validate(&self) -> Result<()> {
        if self.group > 15 || self.channel > 15 || self.key > 127 || self.voice == 0 {
            Err(MidiError::InvalidMessage)
        } else {
            Ok(())
        }
    }
    /// One atomic pair; fixed length and 7-bit-clean data with a checksum.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = Vec::with_capacity(LATTICE_METADATA_BYTES);
        bytes.extend_from_slice(PREFIX);
        bytes.extend_from_slice(&[self.group, self.channel, self.key]);
        put(&mut bytes, self.voice, 10);
        put(&mut bytes, self.sequence, 10);
        put(&mut bytes, self.n_per as u32 as u64, 5);
        put(&mut bytes, self.n_gen as u32 as u64, 5);
        let sum: u32 = bytes[1..].iter().map(|b| u32::from(*b)).sum();
        bytes.push(((128 - sum % 128) % 128) as u8);
        bytes.push(0xf7);
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != LATTICE_METADATA_BYTES
            || !bytes.starts_with(PREFIX)
            || bytes[48] != 0xf7
            || bytes[1..48].iter().any(|b| *b > 127)
        {
            return Err(MidiError::InvalidMessage);
        }
        if bytes[1..48].iter().map(|b| u32::from(*b)).sum::<u32>() % 128 != 0 {
            return Err(MidiError::IntegrityMismatch);
        }
        let value = Self {
            group: bytes[14],
            channel: bytes[15],
            key: bytes[16],
            voice: get(&bytes[17..27], 64)?,
            sequence: get(&bytes[27..37], 64)?,
            n_per: get(&bytes[37..42], 32)? as u32 as i32,
            n_gen: get(&bytes[42..47], 32)? as u32 as i32,
        };
        value.validate()?;
        Ok(value)
    }
}
