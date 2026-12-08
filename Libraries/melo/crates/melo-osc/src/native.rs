// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{OscError, OscMessage, OscValue, Result};
use melo_realtime_export::{
    DtDefinition, DtSnapshot, DtTuning, ExpressionSnapshot, LatticePoint, PRIME_BASIS_11_LIMIT,
};

pub const TUNING_STATE_ADDRESS: &str = "/melo/v1/tuning/state";
pub const DIAGNOSTIC_ADDRESS: &str = "/melo/v1/diagnostic";

pub fn encode_tuning_state(snapshot: &DtSnapshot) -> Result<OscMessage> {
    let definition = snapshot.definition();
    let tuning = snapshot.tuning();
    OscMessage::new(
        TUNING_STATE_ADDRESS,
        vec![
            OscValue::Int(i32::from(snapshot.schema_version())),
            OscValue::String(snapshot.revision().to_string()),
            OscValue::String(definition.informative_name().to_owned()),
            OscValue::String(format_u8s(&definition.prime_basis())),
            OscValue::String(format_monzo(definition.period_monzo())),
            OscValue::String(format_monzo(definition.generator_monzo())),
            OscValue::String(format_monzos(definition.comma_monzos())),
            OscValue::String(format_monzos(definition.subgroup_basis_monzos())),
            OscValue::String(definition.canonical_mapping().to_owned()),
            OscValue::Int(i32::from(definition.prime_limit())),
            OscValue::Float(tuning.period_cents() as f32),
            OscValue::Float(tuning.generator_cents() as f32),
            OscValue::Float(tuning.reference_tone_hz() as f32),
            OscValue::Float(tuning.tone_diamond_x()),
            OscValue::Float(tuning.tone_diamond_y()),
            OscValue::String(snapshot.effective_sequence().to_string()),
            OscValue::String(hex_lower(snapshot.fingerprint().sha256())),
        ],
    )
}

pub fn decode_tuning_state(message: &OscMessage) -> Result<DtSnapshot> {
    if message.address != TUNING_STATE_ADDRESS
        || message.type_tags() != ",issssssssifffffss"
        || message.arguments.len() != 17
    {
        return Err(OscError::InvalidPacket);
    }
    let schema = int_arg(message, 0)?;
    let schema = u16::try_from(schema).map_err(|_| OscError::InvalidPacket)?;
    let revision = parse_u64(string_arg(message, 1)?)?;
    let name = string_arg(message, 2)?;
    let basis = parse_u8_basis(string_arg(message, 3)?)?;
    if basis != PRIME_BASIS_11_LIMIT {
        return Err(OscError::InvalidString);
    }
    let period = parse_monzo(string_arg(message, 4)?)?;
    let generator = parse_monzo(string_arg(message, 5)?)?;
    let commas = parse_monzos(string_arg(message, 6)?, false)?;
    let subgroup = parse_monzos(string_arg(message, 7)?, true)?;
    let mapping = string_arg(message, 8)?;
    let prime_limit = u8::try_from(int_arg(message, 9)?).map_err(|_| OscError::InvalidPacket)?;
    let tuning = DtTuning::new(
        f64::from(float_arg(message, 10)?),
        f64::from(float_arg(message, 11)?),
        f64::from(float_arg(message, 12)?),
        float_arg(message, 13)?,
        float_arg(message, 14)?,
    )
    .map_err(|_| OscError::InvalidPacket)?;
    let effective_sequence = parse_u64(string_arg(message, 15)?)?;
    let fingerprint = parse_hex_32(string_arg(message, 16)?)?;
    let definition = DtDefinition::new(
        name,
        basis,
        period,
        generator,
        commas,
        subgroup,
        mapping,
        prime_limit,
    )
    .map_err(|_| OscError::InvalidString)?;
    DtSnapshot::from_received(
        schema,
        revision,
        definition,
        tuning,
        effective_sequence,
        fingerprint,
    )
    .map_err(|error| match error.code() {
        melo_realtime_export::ExportDiagnosticCode::FingerprintMismatch => {
            OscError::FingerprintMismatch
        }
        _ => OscError::InvalidPacket,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeOscNoteStart {
    pub wire_voice_slot: i32,
    pub lattice: LatticePoint,
    pub strength: f32,
    pub snapshot_revision: u64,
    pub frequency_hz: f32,
}

/// The wire-scope gate for nGen: OSC packets carry lattice points only
/// inside the canonical vocabulary's chain span. (The -17..=17 span mirrors
/// melo-note-class MIN_NGEN/MAX_NGEN; wiring those consts in directly would
/// add a workspace dependency - a separate decision, per the r6 refuter.)
pub(crate) fn validate_n_gen_scope(n_gen: i32) -> Result<()> {
    if (-17..=17).contains(&n_gen) {
        Ok(())
    } else {
        Err(OscError::LatticeOutOfScope)
    }
}

pub fn encode_note_start(player: u8, note: NativeOscNoteStart) -> Result<OscMessage> {
    validate_n_gen_scope(note.lattice.n_gen())?;
    if !(1..=99).contains(&player)
        || note.wire_voice_slot <= 0
        || !note.strength.is_finite()
        || !(0.0..=1.0).contains(&note.strength)
        || !note.frequency_hz.is_finite()
        || note.frequency_hz <= 0.0
    {
        return Err(OscError::InvalidPacket);
    }
    OscMessage::new(
        format!("/melo/v1/player_{player:02}/note/on"),
        vec![
            OscValue::Int(note.wire_voice_slot),
            OscValue::Int(note.lattice.n_per()),
            OscValue::Int(note.lattice.n_gen()),
            OscValue::Float(note.strength),
            OscValue::String(note.snapshot_revision.to_string()),
            OscValue::Float(note.frequency_hz),
        ],
    )
}

pub fn encode_note_end(player: u8, wire_voice_slot: i32) -> Result<OscMessage> {
    if !(1..=99).contains(&player) || wire_voice_slot <= 0 {
        return Err(OscError::InvalidPacket);
    }
    OscMessage::new(
        format!("/melo/v1/player_{player:02}/note/off"),
        vec![OscValue::Int(wire_voice_slot)],
    )
}

pub fn encode_expression(
    player: u8,
    snapshot_revision: u64,
    expression: ExpressionSnapshot,
) -> Result<OscMessage> {
    if !(1..=99).contains(&player) {
        return Err(OscError::InvalidPacket);
    }
    OscMessage::new(
        format!("/melo/v1/player_{player:02}/expression"),
        vec![
            OscValue::String(snapshot_revision.to_string()),
            OscValue::Float(expression.arousal()),
            OscValue::Float(expression.blue_axis()),
            OscValue::Float(expression.motion_vibrato_intensity()),
            OscValue::Float(expression.tremolo_intensity()),
        ],
    )
}

pub(crate) fn parse_note_address(address: &str, suffix: &str) -> Option<u8> {
    let middle = address
        .strip_prefix("/melo/v1/player_")?
        .strip_suffix(suffix)?;
    if middle.len() != 2 || !middle.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let player = middle.parse::<u8>().ok()?;
    (1..=99).contains(&player).then_some(player)
}

pub(crate) fn int_arg(message: &OscMessage, index: usize) -> Result<i32> {
    match message.arguments.get(index) {
        Some(OscValue::Int(value)) => Ok(*value),
        _ => Err(OscError::InvalidPacket),
    }
}

pub(crate) fn float_arg(message: &OscMessage, index: usize) -> Result<f32> {
    match message.arguments.get(index) {
        Some(OscValue::Float(value)) if value.is_finite() => Ok(*value),
        _ => Err(OscError::InvalidPacket),
    }
}

pub(crate) fn string_arg(message: &OscMessage, index: usize) -> Result<String> {
    match message.arguments.get(index) {
        Some(OscValue::String(value)) => Ok(value.clone()),
        _ => Err(OscError::InvalidPacket),
    }
}

fn format_u8s(values: &[u8]) -> String {
    values
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn format_monzo(values: [i32; 5]) -> String {
    values
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn format_monzos(values: &[[i32; 5]]) -> String {
    values
        .iter()
        .copied()
        .map(format_monzo)
        .collect::<Vec<_>>()
        .join(";")
}

fn parse_u64(value: String) -> Result<u64> {
    if value.is_empty()
        || value.starts_with('+')
        || value.len() > 1 && value.starts_with('0')
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(OscError::InvalidString);
    }
    value.parse().map_err(|_| OscError::InvalidString)
}

fn parse_u8_basis(value: String) -> Result<[u8; 5]> {
    let parts = value.split(',').collect::<Vec<_>>();
    if parts.len() != 5 {
        return Err(OscError::InvalidString);
    }
    let mut basis = [0; 5];
    for (target, part) in basis.iter_mut().zip(parts) {
        *target = parse_canonical_i32(part)?
            .try_into()
            .map_err(|_| OscError::InvalidString)?;
    }
    Ok(basis)
}

fn parse_monzo(value: String) -> Result<[i32; 5]> {
    let parts = value.split(',').collect::<Vec<_>>();
    if parts.len() != 5 {
        return Err(OscError::InvalidString);
    }
    let mut monzo = [0; 5];
    for (target, part) in monzo.iter_mut().zip(parts) {
        *target = parse_canonical_i32(part)?;
    }
    Ok(monzo)
}

fn parse_monzos(value: String, empty_allowed: bool) -> Result<Vec<[i32; 5]>> {
    if value.is_empty() {
        return if empty_allowed {
            Ok(Vec::new())
        } else {
            Err(OscError::InvalidString)
        };
    }
    value
        .split(';')
        .map(|part| parse_monzo(part.to_owned()))
        .collect()
}

fn parse_canonical_i32(value: &str) -> Result<i32> {
    if value.is_empty()
        || value.starts_with('+')
        || value == "-0"
        || value.len() > 1 && value.starts_with('0')
        || value.starts_with("-0")
    {
        return Err(OscError::InvalidString);
    }
    value.parse().map_err(|_| OscError::InvalidString)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        value.push(char::from(HEX[usize::from(byte >> 4)]));
        value.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    value
}

fn parse_hex_32(value: String) -> Result<[u8; 32]> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(OscError::InvalidString);
    }
    let mut bytes = [0; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        bytes[index] = (hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?;
    }
    Ok(bytes)
}

fn hex_nibble(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(OscError::InvalidString),
    }
}
