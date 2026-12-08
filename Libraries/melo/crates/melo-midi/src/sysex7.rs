// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Configuration-rate SysEx7 UMP envelope for the existing MIDI-CI codecs.
use crate::{MidiError, Result, UmpPacket};

pub fn sysex7_ump_encode(message: &[u8], group: u8) -> Result<Vec<UmpPacket>> {
    if group > 15
        || message.len() < 2
        || message.len() > 16384
        || message[0] != 0xf0
        || *message.last().unwrap() != 0xf7
        || message[1..message.len() - 1].iter().any(|b| *b > 127)
    {
        return Err(MidiError::InvalidMessage);
    }
    let body = &message[1..message.len() - 1];
    let chunks = body.len().div_ceil(6).max(1);
    let mut result = Vec::with_capacity(chunks);
    for index in 0..chunks {
        let start = index * 6;
        let end = (start + 6).min(body.len());
        let status = if chunks == 1 {
            0
        } else if index == 0 {
            1
        } else if index + 1 == chunks {
            3
        } else {
            2
        };
        let mut bytes = [0u8; 8];
        bytes[0] = 0x30 | group;
        bytes[1] = (status << 4) | (end - start) as u8;
        bytes[2..2 + end - start].copy_from_slice(&body[start..end]);
        result.push(UmpPacket::new64(
            u32::from_be_bytes(bytes[..4].try_into().unwrap()),
            u32::from_be_bytes(bytes[4..].try_into().unwrap()),
        ));
    }
    Ok(result)
}
#[derive(Clone)]
pub struct SysEx7Assembler<const N: usize> {
    bytes: [u8; N],
    len: usize,
    group: Option<u8>,
}
impl<const N: usize> Default for SysEx7Assembler<N> {
    fn default() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
            group: None,
        }
    }
}
impl<const N: usize> SysEx7Assembler<N> {
    pub fn reset(&mut self) {
        self.len = 0;
        self.group = None;
    }
    pub fn ingest(&mut self, packet: UmpPacket) -> Result<Option<Vec<u8>>> {
        let result = self.ingest_checked(packet);
        if result.is_err() {
            self.reset();
        }
        result
    }
    fn ingest_checked(&mut self, packet: UmpPacket) -> Result<Option<Vec<u8>>> {
        if packet.words().len() != 2 || packet.words()[0] >> 28 != 3 {
            return Err(MidiError::InvalidMessage);
        }
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&packet.words()[0].to_be_bytes());
        bytes[4..].copy_from_slice(&packet.words()[1].to_be_bytes());
        let status = bytes[1] >> 4;
        let count = (bytes[1] & 15) as usize;
        let group = bytes[0] & 15;
        if status > 3 || count > 6 || bytes[2..2 + count].iter().any(|b| *b > 127) {
            return Err(MidiError::InvalidMessage);
        }
        match status {
            0 | 1 if self.group.is_some() => return Err(MidiError::SequenceGap),
            2 | 3 if self.group != Some(group) => return Err(MidiError::SequenceGap),
            _ => {}
        }
        if self.len + count > N {
            return Err(MidiError::QueueFull { max: N });
        }
        self.bytes[self.len..self.len + count].copy_from_slice(&bytes[2..2 + count]);
        self.len += count;
        if status == 0 || status == 3 {
            let mut result = Vec::with_capacity(self.len + 2);
            result.push(0xf0);
            result.extend_from_slice(&self.bytes[..self.len]);
            result.push(0xf7);
            self.reset();
            Ok(Some(result))
        } else {
            self.group = Some(group);
            Ok(None)
        }
    }
}
