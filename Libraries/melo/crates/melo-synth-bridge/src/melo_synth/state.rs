// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The MeloPresto Synth state envelope — versioned, transactional, self-describing.
//!
//! Layout (little-endian, version 2):
//!
//! ```text
//! magic            8 bytes  "MeloSynt"
//! plugin identity  16 bytes PLUGIN_IDENTITY "MeloSynthStatev1"
//! envelope version u32      2
//! instrument name  u16 len + UTF-8 bytes (the selected MeloPresto Sound's name)
//! parameter count  u32      8
//! parameters       count × (u32 id, f64 plain value)
//! ```
//!
//! No live voices, host note identifiers, absolute paths, pointers or cache
//! locations are stored. Decoding is all-or-nothing: any malformed,
//! truncated or unknown-version input is rejected as a whole and the caller
//! keeps its prior state. Version 1's six-parameter envelopes remain readable;
//! the adapter restores their missing Tone Diamond point from the selected
//! MeloPresto Sound through the Kernel API.

use super::registry::{ParamSpec, PARAM_IDS, STATE_VERSION_1, STATE_VERSION_2};

/// The envelope's first eight bytes. The field holds eight bytes and the name
/// `MeloSynth` has nine, so the tag is the name cut to eight bytes.
pub const MAGIC: &[u8; 8] = b"MeloSynt";
/// The plug-in identity, the 16 bytes `MeloSynthStatev1`. A new envelope layout
/// changes the envelope version, not this identity.
pub const PLUGIN_IDENTITY: [u8; 16] = *b"MeloSynthStatev1";
pub const ENVELOPE_VERSION: u32 = STATE_VERSION_2;
pub const MAX_INSTRUMENT_NAME_BYTES: usize = 256;

/// A decoded state: the instrument name and the plain parameter values
/// in registry order.
#[derive(Debug, Clone, PartialEq)]
pub struct StateSnapshot {
    pub instrument_name: String,
    pub plain: [f64; 8],
    pub source_version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateError {
    Truncated,
    BadMagic,
    WrongPlugin,
    UnknownVersion(u32),
    BadInstrumentName,
    BadParameterCount(u32),
    UnknownParameter(u32),
    DuplicateParameter(u32),
    NonFiniteValue(u32),
}

pub fn encode(snapshot: &StateSnapshot) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + snapshot.instrument_name.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PLUGIN_IDENTITY);
    out.extend_from_slice(&ENVELOPE_VERSION.to_le_bytes());
    let name = snapshot.instrument_name.as_bytes();
    let len = name.len().min(u16::MAX as usize) as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&name[..len as usize]);
    out.extend_from_slice(&(PARAM_IDS.len() as u32).to_le_bytes());
    for (i, id) in PARAM_IDS.iter().enumerate() {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&snapshot.plain[i].to_le_bytes());
    }
    out
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], StateError> {
        if self.pos + n > self.data.len() {
            return Err(StateError::Truncated);
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, StateError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, StateError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f64(&mut self) -> Result<f64, StateError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(f64::from_le_bytes(a))
    }
}

/// Decode and fully validate an envelope; `specs` supplies the legal ranges
/// (values are clamped into range, non-finite values are rejected).
pub fn decode(bytes: &[u8], specs: &[ParamSpec; 8]) -> Result<StateSnapshot, StateError> {
    let mut r = Reader {
        data: bytes,
        pos: 0,
    };
    if r.take(8)? != MAGIC {
        return Err(StateError::BadMagic);
    }
    if r.take(16)? != PLUGIN_IDENTITY {
        return Err(StateError::WrongPlugin);
    }
    let version = r.u32()?;
    if version != STATE_VERSION_1 && version != STATE_VERSION_2 {
        return Err(StateError::UnknownVersion(version));
    }
    let name_len = r.u16()? as usize;
    if name_len > MAX_INSTRUMENT_NAME_BYTES {
        return Err(StateError::BadInstrumentName);
    }
    let name = std::str::from_utf8(r.take(name_len)?).map_err(|_| StateError::BadInstrumentName)?;
    if name.is_empty() || name.contains('\0') || name.contains('/') || name.contains('\\') {
        return Err(StateError::BadInstrumentName);
    }
    let count = r.u32()?;
    let expected_count = specs
        .iter()
        .filter(|spec| spec.state_version <= version)
        .count();
    if count as usize != expected_count {
        return Err(StateError::BadParameterCount(count));
    }
    let mut plain = std::array::from_fn(|i| specs[i].default);
    let mut seen = [false; 8];
    for _ in 0..count {
        let id = r.u32()?;
        let value = r.f64()?;
        let idx = ParamSpec::index_of(id).ok_or(StateError::UnknownParameter(id))?;
        if specs[idx].state_version > version {
            return Err(StateError::UnknownParameter(id));
        }
        if seen[idx] {
            return Err(StateError::DuplicateParameter(id));
        }
        if !value.is_finite() {
            return Err(StateError::NonFiniteValue(id));
        }
        seen[idx] = true;
        plain[idx] = value.clamp(specs[idx].min, specs[idx].max);
    }
    Ok(StateSnapshot {
        instrument_name: name.to_string(),
        plain,
        source_version: version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::melo_synth::registry::registry;

    fn specs() -> [ParamSpec; 8] {
        registry(30, 0)
    }

    fn sample() -> StateSnapshot {
        StateSnapshot {
            instrument_name: "Capiano".into(),
            plain: [0.7, -0.25, 0.5, 696.58, 1200.0, 50.0, 100.0, 6.0],
            source_version: STATE_VERSION_2,
        }
    }

    fn encode_version_1(snapshot: &StateSnapshot) -> Vec<u8> {
        let specs = specs();
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&PLUGIN_IDENTITY);
        out.extend_from_slice(&STATE_VERSION_1.to_le_bytes());
        let name = snapshot.instrument_name.as_bytes();
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&6u32.to_le_bytes());
        for (i, id) in PARAM_IDS.iter().enumerate() {
            if specs[i].state_version <= STATE_VERSION_1 {
                out.extend_from_slice(&id.to_le_bytes());
                out.extend_from_slice(&snapshot.plain[i].to_le_bytes());
            }
        }
        out
    }

    #[test]
    fn round_trips() {
        let bytes = encode(&sample());
        assert_eq!(decode(&bytes, &specs()).unwrap(), sample());
        assert_eq!(&bytes[..8], MAGIC);
        assert_eq!(&bytes[8..24], &PLUGIN_IDENTITY);
        assert_eq!(&bytes[..24], b"MeloSyntMeloSynthStatev1");
    }

    #[test]
    fn version_1_state_remains_readable_with_new_parameters_marked_default() {
        let decoded = decode(&encode_version_1(&sample()), &specs()).unwrap();
        assert_eq!(decoded.source_version, STATE_VERSION_1);
        assert_eq!(decoded.instrument_name, "Capiano");
        assert_eq!(decoded.plain[5], ParamSpec::tone_diamond_x().default);
        assert_eq!(decoded.plain[6], ParamSpec::tone_diamond_y().default);
        assert_eq!(decoded.plain[7], 6.0);
    }

    #[test]
    fn truncated_inputs_are_rejected_at_every_length() {
        let bytes = encode(&sample());
        for cut in 0..bytes.len() {
            assert!(
                decode(&bytes[..cut], &specs()).is_err(),
                "prefix of {cut} bytes must be rejected"
            );
        }
    }

    #[test]
    fn bad_magic_wrong_plugin_and_unknown_version_are_rejected() {
        let good = encode(&sample());
        let mut m = good.clone();
        m[0] = b'X';
        assert_eq!(decode(&m, &specs()), Err(StateError::BadMagic));
        let mut p = good.clone();
        p[8] ^= 0xFF;
        assert_eq!(decode(&p, &specs()), Err(StateError::WrongPlugin));
        let mut v = good.clone();
        v[24..28].copy_from_slice(&9u32.to_le_bytes());
        assert_eq!(decode(&v, &specs()), Err(StateError::UnknownVersion(9)));
        assert_eq!(decode(&[], &specs()), Err(StateError::Truncated));
    }

    #[test]
    fn unknown_duplicate_and_non_finite_parameters_are_rejected_and_values_clamp() {
        let mut snap = sample();
        snap.plain[0] = 7.0; // out of range → clamps on decode
        let bytes = encode(&snap);
        let decoded = decode(&bytes, &specs()).unwrap();
        assert_eq!(decoded.plain[0], 1.0);

        // Replace the first parameter id by an unknown one.
        let mut b = encode(&sample());
        let name_len = 7;
        let first_id_at = 8 + 16 + 4 + 2 + name_len + 4;
        b[first_id_at..first_id_at + 4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        assert_eq!(
            decode(&b, &specs()),
            Err(StateError::UnknownParameter(0xDEAD_BEEF))
        );
        // Duplicate: make the second id equal the first.
        let mut b = encode(&sample());
        let second_id_at = first_id_at + 12;
        b[second_id_at..second_id_at + 4].copy_from_slice(&PARAM_IDS[0].to_le_bytes());
        assert_eq!(
            decode(&b, &specs()),
            Err(StateError::DuplicateParameter(PARAM_IDS[0]))
        );
        // Non-finite value.
        let mut b = encode(&sample());
        b[first_id_at + 4..first_id_at + 12].copy_from_slice(&f64::NAN.to_le_bytes());
        assert_eq!(
            decode(&b, &specs()),
            Err(StateError::NonFiniteValue(PARAM_IDS[0]))
        );
    }

    #[test]
    fn envelope_stores_no_paths_pointers_or_voices() {
        let bytes = encode(&sample());
        // 8 magic + 16 identity + 4 version + 2 + 7 name + 4 count + 8 × 12
        assert_eq!(bytes.len(), 8 + 16 + 4 + 2 + 7 + 4 + 8 * 12);
        assert!(!String::from_utf8_lossy(&bytes).contains('/'));
    }
}
