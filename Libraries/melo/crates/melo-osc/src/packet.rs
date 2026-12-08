// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{OscError, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum OscValue {
    Int(i32),
    Float(f32),
    String(String),
    Blob(Vec<u8>),
}

impl OscValue {
    const fn tag(&self) -> char {
        match self {
            Self::Int(_) => 'i',
            Self::Float(_) => 'f',
            Self::String(_) => 's',
            Self::Blob(_) => 'b',
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OscMessage {
    pub address: String,
    pub arguments: Vec<OscValue>,
}

impl OscMessage {
    pub fn new(address: impl Into<String>, arguments: Vec<OscValue>) -> Result<Self> {
        let address = address.into();
        validate_osc_address(&address)?;
        for argument in &arguments {
            match argument {
                OscValue::Float(value) if !value.is_finite() => {
                    return Err(OscError::InvalidPacket);
                }
                OscValue::String(value) if value.as_bytes().contains(&0) => {
                    return Err(OscError::InvalidString);
                }
                _ => {}
            }
        }
        Ok(Self { address, arguments })
    }

    pub fn type_tags(&self) -> String {
        let mut tags = String::with_capacity(self.arguments.len() + 1);
        tags.push(',');
        for argument in &self.arguments {
            tags.push(argument.tag());
        }
        tags
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        validate_osc_address(&self.address)?;
        let mut bytes = Vec::with_capacity(128);
        encode_string(&mut bytes, &self.address)?;
        encode_string(&mut bytes, &self.type_tags())?;
        for argument in &self.arguments {
            match argument {
                OscValue::Int(value) => bytes.extend_from_slice(&value.to_be_bytes()),
                OscValue::Float(value) if value.is_finite() => {
                    bytes.extend_from_slice(&value.to_bits().to_be_bytes());
                }
                OscValue::Float(_) => return Err(OscError::InvalidPacket),
                OscValue::String(value) => encode_string(&mut bytes, value)?,
                OscValue::Blob(value) => {
                    let len = i32::try_from(value.len()).map_err(|_| OscError::MessageTooLarge)?;
                    bytes.extend_from_slice(&len.to_be_bytes());
                    bytes.extend_from_slice(value);
                    pad_zero(&mut bytes);
                }
            }
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(b"#bundle") {
            return Err(OscError::NonstandardTypeTag);
        }
        let mut cursor = 0;
        let address = decode_string(bytes, &mut cursor)?;
        validate_osc_address(&address)?;
        let tags = decode_string(bytes, &mut cursor)?;
        let Some(tags) = tags.strip_prefix(',') else {
            return Err(OscError::InvalidPacket);
        };
        let mut arguments = Vec::with_capacity(tags.len());
        for tag in tags.chars() {
            let value = match tag {
                'i' => OscValue::Int(i32::from_be_bytes(take4(bytes, &mut cursor)?)),
                'f' => {
                    let value = f32::from_bits(u32::from_be_bytes(take4(bytes, &mut cursor)?));
                    if !value.is_finite() {
                        return Err(OscError::InvalidPacket);
                    }
                    OscValue::Float(value)
                }
                's' => OscValue::String(decode_string(bytes, &mut cursor)?),
                'b' => {
                    let len = i32::from_be_bytes(take4(bytes, &mut cursor)?);
                    let len = usize::try_from(len).map_err(|_| OscError::InvalidPacket)?;
                    let end = cursor.checked_add(len).ok_or(OscError::InvalidPacket)?;
                    let value = bytes
                        .get(cursor..end)
                        .ok_or(OscError::InvalidPacket)?
                        .to_vec();
                    cursor = padded(end);
                    if cursor > bytes.len() || bytes[end..cursor].iter().any(|byte| *byte != 0) {
                        return Err(OscError::InvalidPacket);
                    }
                    OscValue::Blob(value)
                }
                _ => return Err(OscError::NonstandardTypeTag),
            };
            arguments.push(value);
        }
        if cursor != bytes.len() {
            return Err(OscError::InvalidPacket);
        }
        Ok(Self { address, arguments })
    }
}

pub fn validate_osc_address(address: &str) -> Result<()> {
    if !address.starts_with('/')
        || address.len() < 2
        || address.ends_with('/')
        || address.contains("//")
        || !address.is_ascii()
        || address.bytes().any(|byte| {
            byte == 0
                || byte.is_ascii_control()
                || matches!(
                    byte,
                    b' ' | b'#' | b'*' | b',' | b'?' | b'[' | b']' | b'{' | b'}'
                )
        })
    {
        return Err(OscError::InvalidAddress);
    }
    Ok(())
}

fn encode_string(target: &mut Vec<u8>, value: &str) -> Result<()> {
    if value.as_bytes().contains(&0) {
        return Err(OscError::InvalidString);
    }
    target.extend_from_slice(value.as_bytes());
    target.push(0);
    pad_zero(target);
    Ok(())
}

fn decode_string(source: &[u8], cursor: &mut usize) -> Result<String> {
    let relative_end = source
        .get(*cursor..)
        .ok_or(OscError::InvalidPacket)?
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(OscError::InvalidPacket)?;
    let end = *cursor + relative_end;
    let text = std::str::from_utf8(&source[*cursor..end])
        .map_err(|_| OscError::InvalidString)?
        .to_owned();
    let next = padded(end + 1);
    if next > source.len() || source[end + 1..next].iter().any(|byte| *byte != 0) {
        return Err(OscError::InvalidPacket);
    }
    *cursor = next;
    Ok(text)
}

fn take4(source: &[u8], cursor: &mut usize) -> Result<[u8; 4]> {
    let end = cursor.checked_add(4).ok_or(OscError::InvalidPacket)?;
    let value = source
        .get(*cursor..end)
        .ok_or(OscError::InvalidPacket)?
        .try_into()
        .expect("four-byte OSC scalar");
    *cursor = end;
    Ok(value)
}

fn padded(len: usize) -> usize {
    (len + 3) & !3
}

fn pad_zero(target: &mut Vec<u8>) {
    target.resize(padded(target.len()), 0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OscDatagram<const B: usize> {
    bytes: [u8; B],
    len: usize,
}

impl<const B: usize> OscDatagram<B> {
    pub fn from_message(message: &OscMessage) -> Result<Self> {
        let encoded = message.encode()?;
        if encoded.len() > B {
            return Err(OscError::MessageTooLarge);
        }
        let mut bytes = [0; B];
        bytes[..encoded.len()].copy_from_slice(&encoded);
        Ok(Self {
            bytes,
            len: encoded.len(),
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OscDatagramQueue<const N: usize, const B: usize> {
    slots: [Option<OscDatagram<B>>; N],
    head: usize,
    len: usize,
}

impl<const N: usize, const B: usize> Default for OscDatagramQueue<N, B> {
    fn default() -> Self {
        Self {
            slots: [None; N],
            head: 0,
            len: 0,
        }
    }
}

impl<const N: usize, const B: usize> OscDatagramQueue<N, B> {
    pub fn push(&mut self, datagram: OscDatagram<B>) -> Result<()> {
        if self.len == N || N == 0 {
            return Err(OscError::Backpressure);
        }
        let index = (self.head + self.len) % N;
        self.slots[index] = Some(datagram);
        self.len += 1;
        Ok(())
    }

    pub fn pop(&mut self) -> Option<OscDatagram<B>> {
        if self.len == 0 || N == 0 {
            return None;
        }
        let value = self.slots[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        value
    }
}
