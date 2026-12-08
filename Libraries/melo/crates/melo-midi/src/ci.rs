// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{MidiError, Result};

pub const MIDI_CI_SUB_ID_1: u8 = 0x0D;
pub const MIDI_CI_VERSION: u8 = 0x02;
pub const BROADCAST_MUID: Muid = Muid(0x0FFF_FFFF);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Muid(u32);

impl Muid {
    pub const fn new(value: u32) -> Result<Self> {
        if value > 0x0FFF_FFFF {
            return Err(MidiError::InvalidIdentity);
        }
        Ok(Self(value))
    }

    pub const fn value(self) -> u32 {
        self.0
    }

    const fn encoded(self) -> [u8; 4] {
        [
            (self.0 & 0x7F) as u8,
            ((self.0 >> 7) & 0x7F) as u8,
            ((self.0 >> 14) & 0x7F) as u8,
            ((self.0 >> 21) & 0x7F) as u8,
        ]
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 4 || bytes.iter().any(|byte| byte & 0x80 != 0) {
            return Err(MidiError::InvalidMessage);
        }
        Self::new(
            u32::from(bytes[0])
                | u32::from(bytes[1]) << 7
                | u32::from(bytes[2]) << 14
                | u32::from(bytes[3]) << 21,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CiPacket<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> CiPacket<N> {
    fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn push(&mut self, byte: u8) -> Result<()> {
        if byte & 0x80 != 0 && !matches!(byte, 0xF0 | 0xF7) {
            return Err(MidiError::InvalidMessage);
        }
        let slot = self.bytes.get_mut(self.len).ok_or(MidiError::QueueFull { max: N })?;
        *slot = byte;
        self.len += 1;
        Ok(())
    }

    fn extend(&mut self, bytes: &[u8]) -> Result<()> {
        for byte in bytes {
            self.push(*byte)?;
        }
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiDiscoveryKind {
    Inquiry,
    Reply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CiDiscovery {
    pub kind: CiDiscoveryKind,
    pub device_id: u8,
    pub source: Muid,
    pub destination: Muid,
    pub manufacturer: [u8; 3],
    pub family: [u8; 2],
    pub model: [u8; 2],
    pub software_version: [u8; 4],
    pub capability_flags: u8,
    pub maximum_sysex_size: u32,
    pub output_path_id: u8,
    /// Present only in replies; 0x7f means no declared Function Block.
    pub function_block: Option<u8>,
}

impl CiDiscovery {
    pub fn encode(self) -> Result<CiPacket<40>> {
        if self.device_id != 0x7F
            || (self.kind == CiDiscoveryKind::Inquiry && self.destination != BROADCAST_MUID)
            || self
                .manufacturer
                .iter()
                .chain(self.family.iter())
                .chain(self.model.iter())
                .chain(self.software_version.iter())
                .any(|byte| byte & 0x80 != 0)
            || self.capability_flags & 0x80 != 0
            || self.output_path_id > 127
            || self.maximum_sysex_size > 0x0FFF_FFFF
            || (self.kind == CiDiscoveryKind::Inquiry && self.function_block.is_some())
            || (self.kind == CiDiscoveryKind::Reply
                && !self.function_block.is_some_and(|n| n <= 127))
        {
            return Err(MidiError::InvalidMessage);
        }
        let sub_id_2 = match self.kind {
            CiDiscoveryKind::Inquiry => 0x70,
            CiDiscoveryKind::Reply => 0x71,
        };
        let mut packet = CiPacket::new();
        encode_ci_header(
            &mut packet,
            self.device_id,
            sub_id_2,
            self.source,
            self.destination,
        )?;
        packet.extend(&self.manufacturer)?;
        packet.extend(&self.family)?;
        packet.extend(&self.model)?;
        packet.extend(&self.software_version)?;
        packet.push(self.capability_flags)?;
        packet.extend(&Muid(self.maximum_sysex_size).encoded())?;
        packet.push(self.output_path_id)?;
        if let Some(function_block) = self.function_block {
            packet.push(function_block)?;
        }
        packet.push(0xF7)?;
        Ok(packet)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let header = decode_ci_header(bytes)?;
        if bytes.len() != (if header.sub_id_2 == 0x71 { 33 } else { 32 })
            || header.device_id != 0x7F
            || !matches!(header.sub_id_2, 0x70 | 0x71)
            || (header.sub_id_2 == 0x70 && header.destination != BROADCAST_MUID)
        {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            kind: if header.sub_id_2 == 0x70 {
                CiDiscoveryKind::Inquiry
            } else {
                CiDiscoveryKind::Reply
            },
            device_id: header.device_id,
            source: header.source,
            destination: header.destination,
            manufacturer: bytes[14..17].try_into().expect("fixed discovery field"),
            family: bytes[17..19].try_into().expect("fixed discovery field"),
            model: bytes[19..21].try_into().expect("fixed discovery field"),
            software_version: bytes[21..25].try_into().expect("fixed discovery field"),
            capability_flags: bytes[25],
            maximum_sysex_size: Muid::decode(&bytes[26..30])?.value(),
            output_path_id: bytes[30],
            function_block: if header.sub_id_2 == 0x71 {
                Some(bytes[31])
            } else {
                None
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileId(pub [u8; 5]);

impl ProfileId {
    pub const fn new(bytes: [u8; 5]) -> Result<Self> {
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] & 0x80 != 0 {
                return Err(MidiError::InvalidIdentity);
            }
            index += 1;
        }
        Ok(Self(bytes))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileOperation {
    Inquiry,
    InquiryReply,
    SetOn,
    SetOff,
    EnabledReport,
    DisabledReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CiProfileMessage {
    pub operation: ProfileOperation,
    pub device_id: u8,
    pub source: Muid,
    pub destination: Muid,
    pub profile: Option<ProfileId>,
    pub channels: u16,
}

impl CiProfileMessage {
    pub fn encode(self) -> Result<CiPacket<32>> {
        if self.channels > 256 {
            return Err(MidiError::InvalidMessage);
        }
        let sub_id_2 = profile_sub_id(self.operation);
        if matches!(
            self.operation,
            ProfileOperation::SetOff | ProfileOperation::DisabledReport
        ) && self.channels != 0
        {
            return Err(MidiError::InvalidMessage);
        }
        let mut packet = CiPacket::new();
        encode_ci_header(
            &mut packet,
            self.device_id,
            sub_id_2,
            self.source,
            self.destination,
        )?;
        match self.operation {
            ProfileOperation::Inquiry => {
                if self.profile.is_some() || self.channels != 0 {
                    return Err(MidiError::InvalidMessage);
                }
            }
            ProfileOperation::InquiryReply => return Err(MidiError::InvalidMessage),
            _ => {
                packet.extend(&self.profile.ok_or(MidiError::InvalidMessage)?.0)?;
                packet.push((self.channels & 0x7F) as u8)?;
                packet.push(((self.channels >> 7) & 0x7F) as u8)?;
            }
        }
        packet.push(0xF7)?;
        Ok(packet)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let header = decode_ci_header(bytes)?;
        let operation = profile_operation(header.sub_id_2)?;
        let expected_len = if operation == ProfileOperation::Inquiry {
            15
        } else {
            22
        };
        if bytes.len() != expected_len || operation == ProfileOperation::InquiryReply {
            return Err(MidiError::InvalidMessage);
        }
        let (profile, channels) = if expected_len == 22 {
            (
                Some(ProfileId::new(
                    bytes[14..19].try_into().expect("profile id"),
                )?),
                u16::from(bytes[19]) | u16::from(bytes[20]) << 7,
            )
        } else {
            (None, 0)
        };
        Ok(Self {
            operation,
            device_id: header.device_id,
            source: header.source,
            destination: header.destination,
            profile,
            channels,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiProfileInquiryReply {
    pub device_id: u8,
    pub source: Muid,
    pub destination: Muid,
    pub enabled: Vec<ProfileId>,
    pub disabled: Vec<ProfileId>,
}

impl CiProfileInquiryReply {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let enabled_count =
            u16::try_from(self.enabled.len()).map_err(|_| MidiError::QueueFull { max: 0x3FFF })?;
        let disabled_count =
            u16::try_from(self.disabled.len()).map_err(|_| MidiError::QueueFull { max: 0x3FFF })?;
        if enabled_count > 0x3FFF || disabled_count > 0x3FFF {
            return Err(MidiError::QueueFull { max: 0x3FFF });
        }
        let mut packet = Vec::with_capacity(19 + 5 * (self.enabled.len() + self.disabled.len()));
        packet.extend_from_slice(&[
            0xF0,
            0x7E,
            self.device_id,
            MIDI_CI_SUB_ID_1,
            0x21,
            MIDI_CI_VERSION,
        ]);
        packet.extend_from_slice(&self.source.encoded());
        packet.extend_from_slice(&self.destination.encoded());
        push_u14(&mut packet, enabled_count);
        for profile in &self.enabled {
            packet.extend_from_slice(&profile.0);
        }
        push_u14(&mut packet, disabled_count);
        for profile in &self.disabled {
            packet.extend_from_slice(&profile.0);
        }
        packet.push(0xF7);
        Ok(packet)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let header = decode_ci_header(bytes)?;
        if header.sub_id_2 != 0x21 {
            return Err(MidiError::InvalidMessage);
        }
        let mut cursor = 14;
        let enabled_count = usize::from(take_u14(bytes, &mut cursor)?);
        let mut enabled = Vec::with_capacity(enabled_count);
        for _ in 0..enabled_count {
            enabled.push(ProfileId::new(
                take_slice(bytes, &mut cursor, 5)?
                    .try_into()
                    .expect("five-byte profile id"),
            )?);
        }
        let disabled_count = usize::from(take_u14(bytes, &mut cursor)?);
        let mut disabled = Vec::with_capacity(disabled_count);
        for _ in 0..disabled_count {
            disabled.push(ProfileId::new(
                take_slice(bytes, &mut cursor, 5)?
                    .try_into()
                    .expect("five-byte profile id"),
            )?);
        }
        if cursor + 1 != bytes.len() || bytes[cursor] != 0xF7 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            device_id: header.device_id,
            source: header.source,
            destination: header.destination,
            enabled,
            disabled,
        })
    }
}

fn profile_sub_id(operation: ProfileOperation) -> u8 {
    match operation {
        ProfileOperation::Inquiry => 0x20,
        ProfileOperation::InquiryReply => 0x21,
        ProfileOperation::SetOn => 0x22,
        ProfileOperation::SetOff => 0x23,
        ProfileOperation::EnabledReport => 0x24,
        ProfileOperation::DisabledReport => 0x25,
    }
}

fn profile_operation(sub_id: u8) -> Result<ProfileOperation> {
    match sub_id {
        0x20 => Ok(ProfileOperation::Inquiry),
        0x21 => Ok(ProfileOperation::InquiryReply),
        0x22 => Ok(ProfileOperation::SetOn),
        0x23 => Ok(ProfileOperation::SetOff),
        0x24 => Ok(ProfileOperation::EnabledReport),
        0x25 => Ok(ProfileOperation::DisabledReport),
        _ => Err(MidiError::InvalidMessage),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CiPropertyCapabilities {
    pub reply: bool,
    pub source: Muid,
    pub destination: Muid,
    pub maximum_simultaneous_requests: u8,
    pub property_exchange_major: u8,
    pub property_exchange_minor: u8,
}

impl CiPropertyCapabilities {
    pub fn encode(self) -> Result<CiPacket<20>> {
        if self.maximum_simultaneous_requests == 0
            || self.maximum_simultaneous_requests > 127
            || self.property_exchange_major > 127
            || self.property_exchange_minor > 127
        {
            return Err(MidiError::InvalidMessage);
        }
        let mut packet = CiPacket::new();
        encode_ci_header(
            &mut packet,
            0x7F,
            if self.reply { 0x31 } else { 0x30 },
            self.source,
            self.destination,
        )?;
        packet.extend(&[
            self.maximum_simultaneous_requests,
            self.property_exchange_major,
            self.property_exchange_minor,
        ])?;
        packet.push(0xF7)?;
        Ok(packet)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let header = decode_ci_header(bytes)?;
        if bytes.len() != 18
            || header.device_id != 0x7F
            || !matches!(header.sub_id_2, 0x30 | 0x31)
            || bytes[14] == 0
        {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            reply: header.sub_id_2 == 0x31,
            source: header.source,
            destination: header.destination,
            maximum_simultaneous_requests: bytes[14],
            property_exchange_major: bytes[15],
            property_exchange_minor: bytes[16],
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyExchangeChunk {
    pub device_id: u8,
    pub source: Muid,
    pub destination: Muid,
    pub request_id: u8,
    pub chunk_index: u16,
    pub chunk_count: u16,
    pub header: Vec<u8>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletePropertyExchange<const H: usize, const B: usize> {
    header: [u8; H],
    header_len: usize,
    body: [u8; B],
    body_len: usize,
}

impl<const H: usize, const B: usize> CompletePropertyExchange<H, B> {
    pub fn header(&self) -> &[u8] {
        &self.header[..self.header_len]
    }

    pub fn body(&self) -> &[u8] {
        &self.body[..self.body_len]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyExchangeAssembler<const H: usize, const B: usize> {
    header: [u8; H],
    header_len: usize,
    body: [u8; B],
    body_len: usize,
    source: Option<Muid>,
    destination: Option<Muid>,
    request_id: Option<u8>,
    chunk_count: u16,
    next_chunk: u16,
}

impl<const H: usize, const B: usize> Default for PropertyExchangeAssembler<H, B> {
    fn default() -> Self {
        Self {
            header: [0; H],
            header_len: 0,
            body: [0; B],
            body_len: 0,
            source: None,
            destination: None,
            request_id: None,
            chunk_count: 0,
            next_chunk: 1,
        }
    }
}

impl<const H: usize, const B: usize> PropertyExchangeAssembler<H, B> {
    pub fn ingest(
        &mut self,
        chunk: PropertyExchangeChunk,
    ) -> Result<Option<CompletePropertyExchange<H, B>>> {
        if self.request_id.is_none() {
            self.begin(&chunk)?;
        } else if self.source != Some(chunk.source)
            || self.destination != Some(chunk.destination)
            || self.request_id != Some(chunk.request_id)
            || self.chunk_count != chunk.chunk_count
            || self.header[..self.header_len] != chunk.header
        {
            self.reset();
            return Err(MidiError::SequenceGap);
        }
        if chunk.chunk_index != self.next_chunk {
            self.reset();
            return Err(MidiError::SequenceGap);
        }
        let Some(end) = self.body_len.checked_add(chunk.body.len()) else {
            self.reset();
            return Err(MidiError::QueueFull { max: B });
        };
        if end > B {
            self.reset();
            return Err(MidiError::QueueFull { max: B });
        }
        self.body[self.body_len..end].copy_from_slice(&chunk.body);
        self.body_len = end;
        self.next_chunk += 1;
        if chunk.chunk_index != chunk.chunk_count {
            return Ok(None);
        }
        let complete = CompletePropertyExchange {
            header: self.header,
            header_len: self.header_len,
            body: self.body,
            body_len: self.body_len,
        };
        self.reset();
        Ok(Some(complete))
    }

    pub fn timeout(&mut self) -> Result<()> {
        if self.request_id.is_none() {
            return Ok(());
        }
        self.reset();
        Err(MidiError::Timeout)
    }

    pub fn reset(&mut self) {
        self.header_len = 0;
        self.body_len = 0;
        self.source = None;
        self.destination = None;
        self.request_id = None;
        self.chunk_count = 0;
        self.next_chunk = 1;
    }

    fn begin(&mut self, chunk: &PropertyExchangeChunk) -> Result<()> {
        if chunk.chunk_index != 1 || chunk.header.len() > H {
            return Err(if chunk.header.len() > H {
                MidiError::QueueFull { max: H }
            } else {
                MidiError::SequenceGap
            });
        }
        self.header[..chunk.header.len()].copy_from_slice(&chunk.header);
        self.header_len = chunk.header.len();
        self.source = Some(chunk.source);
        self.destination = Some(chunk.destination);
        self.request_id = Some(chunk.request_id);
        self.chunk_count = chunk.chunk_count;
        Ok(())
    }
}

impl PropertyExchangeChunk {
    /// M2-101-UM v1.2 Table 36: Set Property Data Reply uses sub-ID 0x37.
    pub fn encode_set_reply(&self) -> Result<Vec<u8>> {
        let mut bytes = self.encode()?;
        bytes[4] = 0x37;
        Ok(bytes)
    }
    pub fn decode_set_reply(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 6 || bytes[4] != 0x37 {
            return Err(MidiError::InvalidMessage);
        }
        let mut request = bytes.to_vec();
        request[4] = 0x36;
        Self::decode(&request)
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        if self.request_id > 127
            || self.chunk_index == 0
            || self.chunk_count == 0
            || self.chunk_index > self.chunk_count
        {
            return Err(MidiError::InvalidMessage);
        }
        if self.device_id != 0x7F || self.header.iter().any(|byte| byte & 0x80 != 0) {
            return Err(MidiError::InvalidMessage);
        }
        let header = self.header.clone();
        let body = mcode7_encode(&self.body);
        let header_len =
            u16::try_from(header.len()).map_err(|_| MidiError::QueueFull { max: 0x3FFF })?;
        let body_len = u16::try_from(body.len()).map_err(|_| MidiError::QueueFull { max: 0x3FFF })?;
        for value in [header_len, body_len, self.chunk_index, self.chunk_count] {
            if value > 0x3FFF {
                return Err(MidiError::QueueFull { max: 0x3FFF });
            }
        }
        let mut packet = Vec::with_capacity(26 + header.len() + body.len());
        packet.extend_from_slice(&[
            0xF0,
            0x7E,
            self.device_id,
            MIDI_CI_SUB_ID_1,
            0x36,
            MIDI_CI_VERSION,
        ]);
        packet.extend_from_slice(&self.source.encoded());
        packet.extend_from_slice(&self.destination.encoded());
        packet.push(self.request_id);
        push_u14(&mut packet, header_len);
        packet.extend_from_slice(&header);
        push_u14(&mut packet, self.chunk_count);
        push_u14(&mut packet, self.chunk_index);
        push_u14(&mut packet, body_len);
        packet.extend_from_slice(&body);
        packet.push(0xF7);
        Ok(packet)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let header = decode_ci_header(bytes)?;
        if header.device_id != 0x7F || header.sub_id_2 != 0x36 || bytes.len() < 24 {
            return Err(MidiError::InvalidMessage);
        }
        let request_id = bytes[14];
        let mut cursor = 15;
        let header_len = usize::from(take_u14(bytes, &mut cursor)?);
        let encoded_header = take_slice(bytes, &mut cursor, header_len)?;
        let chunk_count = take_u14(bytes, &mut cursor)?;
        let chunk_index = take_u14(bytes, &mut cursor)?;
        let body_len = usize::from(take_u14(bytes, &mut cursor)?);
        let encoded_body = take_slice(bytes, &mut cursor, body_len)?;
        if cursor + 1 != bytes.len()
            || bytes[cursor] != 0xF7
            || chunk_index == 0
            || chunk_index > chunk_count
        {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            device_id: header.device_id,
            source: header.source,
            destination: header.destination,
            request_id,
            chunk_index,
            chunk_count,
            header: encoded_header.to_vec(),
            body: mcode7_decode(encoded_body)?,
        })
    }
}

pub fn mcode7_encode(bytes: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(bytes.len() + bytes.len().div_ceil(7));
    for chunk in bytes.chunks(7) {
        let mut prefix = 0_u8;
        for (index, byte) in chunk.iter().copied().enumerate() {
            prefix |= (byte >> 7) << index;
        }
        encoded.push(prefix);
        encoded.extend(chunk.iter().map(|byte| byte & 0x7F));
    }
    encoded
}

pub fn mcode7_decode(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        let prefix = bytes[cursor];
        if prefix & 0x80 != 0 {
            return Err(MidiError::InvalidMessage);
        }
        cursor += 1;
        let remaining = (bytes.len() - cursor).min(7);
        if remaining == 0
            || bytes[cursor..cursor + remaining]
                .iter()
                .any(|byte| byte & 0x80 != 0)
        {
            return Err(MidiError::InvalidMessage);
        }
        for index in 0..remaining {
            decoded.push(bytes[cursor + index] | ((prefix >> index) & 1) << 7);
        }
        cursor += remaining;
    }
    Ok(decoded)
}

struct CiHeader {
    device_id: u8,
    sub_id_2: u8,
    source: Muid,
    destination: Muid,
}

fn encode_ci_header<const N: usize>(
    packet: &mut CiPacket<N>,
    device_id: u8,
    sub_id_2: u8,
    source: Muid,
    destination: Muid,
) -> Result<()> {
    if device_id > 127 || sub_id_2 > 127 {
        return Err(MidiError::InvalidMessage);
    }
    packet.extend(&[
        0xF0,
        0x7E,
        device_id,
        MIDI_CI_SUB_ID_1,
        sub_id_2,
        MIDI_CI_VERSION,
    ])?;
    packet.extend(&source.encoded())?;
    packet.extend(&destination.encoded())?;
    Ok(())
}

fn decode_ci_header(bytes: &[u8]) -> Result<CiHeader> {
    if bytes.len() < 15
        || bytes[0] != 0xF0
        || bytes[1] != 0x7E
        || bytes[2] > 127
        || bytes[3] != MIDI_CI_SUB_ID_1
        || bytes[5] != MIDI_CI_VERSION
        || bytes.last() != Some(&0xF7)
        || bytes[2..bytes.len() - 1]
            .iter()
            .any(|byte| byte & 0x80 != 0)
    {
        return Err(MidiError::InvalidMessage);
    }
    Ok(CiHeader {
        device_id: bytes[2],
        sub_id_2: bytes[4],
        source: Muid::decode(&bytes[6..10])?,
        destination: Muid::decode(&bytes[10..14])?,
    })
}

fn push_u14(target: &mut Vec<u8>, value: u16) {
    target.push((value & 0x7F) as u8);
    target.push(((value >> 7) & 0x7F) as u8);
}

fn take_u14(source: &[u8], cursor: &mut usize) -> Result<u16> {
    let bytes = take_slice(source, cursor, 2)?;
    if bytes.iter().any(|byte| byte & 0x80 != 0) {
        return Err(MidiError::InvalidMessage);
    }
    Ok(u16::from(bytes[0]) | u16::from(bytes[1]) << 7)
}

fn take_slice<'a>(source: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .ok_or(MidiError::IncompleteMessage)?;
    let slice = source
        .get(*cursor..end)
        .ok_or(MidiError::IncompleteMessage)?;
    *cursor = end;
    Ok(slice)
}

/// Common addressing used to route diagnostics without interpreting property data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CiAddress {
    pub device_id: u8,
    pub sub_id_2: u8,
    pub version: u8,
    pub source: Muid,
    pub destination: Muid,
}
pub fn ci_address(bytes: &[u8]) -> Result<CiAddress> {
    if bytes.len() < 15 {
        return Err(MidiError::InvalidMessage);
    }
    let mut normalized = bytes.to_vec();
    normalized[5] = MIDI_CI_VERSION;
    let header = decode_ci_header(&normalized)?;
    Ok(CiAddress {
        device_id: header.device_id,
        sub_id_2: header.sub_id_2,
        version: bytes[5],
        source: header.source,
        destination: header.destination,
    })
}
pub fn ci_nak(source: Muid, original: &[u8], status: u8) -> Result<CiPacket<40>> {
    let address = ci_address(original)?;
    let mut result = CiPacket::new();
    encode_ci_header(&mut result, address.device_id, 0x7f, source, address.source)?;
    result.extend(&[address.sub_id_2, status, 0])?;
    let details = if (0x20..=0x2f).contains(&address.sub_id_2) && original.len() >= 20 {
        original[14..19]
            .try_into()
            .map_err(|_| MidiError::InvalidMessage)?
    } else if (0x34..=0x3f).contains(&address.sub_id_2) && original.len() > 15 {
        [original[14], 0, 0, 0, 0]
    } else {
        [0; 5]
    };
    result.extend(&details)?;
    result.extend(&[0, 0, 0xf7])?;
    Ok(result)
}
pub fn ci_invalidate_muid(source: Muid, target: Muid) -> Result<CiPacket<20>> {
    let mut result = CiPacket::new();
    encode_ci_header(&mut result, 0x7f, 0x7e, source, BROADCAST_MUID)?;
    result.extend(&target.encoded())?;
    result.push(0xf7)?;
    Ok(result)
}
pub fn ci_invalidated_muid(bytes: &[u8]) -> Result<Muid> {
    let address = ci_address(bytes)?;
    if bytes.len() != 19 || address.sub_id_2 != 0x7e || address.destination != BROADCAST_MUID {
        return Err(MidiError::InvalidMessage);
    }
    Muid::decode(&bytes[14..18])
}
