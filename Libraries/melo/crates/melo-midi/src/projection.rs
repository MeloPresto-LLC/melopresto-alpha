// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{MidiError, Result};
use melo_realtime_export::LatticePoint;

pub const MELO_GENERATOR_MIN: i32 = -17;
pub const MELO_GENERATOR_MAX: i32 = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Midi1Projection {
    pub note_number: u8,
}

/// The accidental class of a note-class, and with `channel` the MIDI channel
/// index that carries each class: natural notes, single flats, single
/// sharps, double flats, double sharps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccidentalBank {
    Natural,
    Flat,
    Sharp,
    DoubleFlat,
    DoubleSharp,
}

impl AccidentalBank {
    pub const fn channel(self) -> u8 {
        match self {
            Self::Natural => 0,
            Self::Flat => 1,
            Self::Sharp => 2,
            Self::DoubleFlat => 3,
            Self::DoubleSharp => 4,
        }
    }

    pub const fn accidental_level(self) -> i32 {
        match self {
            Self::Natural => 0,
            Self::Flat => -1,
            Self::Sharp => 1,
            Self::DoubleFlat => -2,
            Self::DoubleSharp => 2,
        }
    }

    pub const fn from_channel(channel: u8) -> Result<Self> {
        match channel {
            0 => Ok(Self::Natural),
            1 => Ok(Self::Flat),
            2 => Ok(Self::Sharp),
            3 => Ok(Self::DoubleFlat),
            4 => Ok(Self::DoubleSharp),
            _ => Err(MidiError::AccidentalBankOverflow),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Midi2Projection {
    pub note_number: u8,
    pub bank: AccidentalBank,
}

fn checked_note(value: i64) -> Result<u8> {
    u8::try_from(value)
        .ok()
        .filter(|value| *value <= 127)
        .ok_or(MidiError::NoteOutOfRange)
}

pub fn project_midi1(lattice: LatticePoint, transpose: LatticePoint) -> Result<Midi1Projection> {
    let n_per = i64::from(lattice.n_per()) + i64::from(transpose.n_per());
    let n_gen = i64::from(lattice.n_gen()) + i64::from(transpose.n_gen());
    let note_number = checked_note(62_i64 + 12_i64 * n_per + 7_i64 * n_gen)?;
    Ok(Midi1Projection { note_number })
}

pub fn invert_midi1(
    note_number: u8,
    transpose: LatticePoint,
    n_gen_min: i32,
    n_gen_max: i32,
) -> Result<LatticePoint> {
    if note_number > 127 || n_gen_min > n_gen_max {
        return Err(MidiError::InverseUndefined);
    }
    let mut recovered = None;
    for transmitted_n_gen in n_gen_min..=n_gen_max {
        let numerator = i64::from(note_number) - 62_i64 - 7_i64 * i64::from(transmitted_n_gen);
        if numerator % 12 != 0 {
            continue;
        }
        let transmitted_n_per = numerator / 12;
        let n_per = transmitted_n_per - i64::from(transpose.n_per());
        let n_gen = i64::from(transmitted_n_gen) - i64::from(transpose.n_gen());
        let point = LatticePoint::new(
            i32::try_from(n_per).map_err(|_| MidiError::InverseUndefined)?,
            i32::try_from(n_gen).map_err(|_| MidiError::InverseUndefined)?,
        );
        if recovered.replace(point).is_some() {
            return Err(MidiError::InverseUndefined);
        }
    }
    recovered.ok_or(MidiError::InverseUndefined)
}

pub fn project_midi2(lattice: LatticePoint) -> Result<Midi2Projection> {
    if !(MELO_GENERATOR_MIN..=MELO_GENERATOR_MAX).contains(&lattice.n_gen()) {
        return Err(MidiError::AccidentalBankOverflow);
    }
    let level = (lattice.n_gen() + 3).div_euclid(7);
    let bank = match level {
        0 => AccidentalBank::Natural,
        -1 => AccidentalBank::Flat,
        1 => AccidentalBank::Sharp,
        -2 => AccidentalBank::DoubleFlat,
        2 => AccidentalBank::DoubleSharp,
        _ => return Err(MidiError::AccidentalBankOverflow),
    };
    let n1 = 62_i64 + 12_i64 * i64::from(lattice.n_per()) + 7_i64 * i64::from(lattice.n_gen());
    let note_number = checked_note(n1 - i64::from(level))?;
    Ok(Midi2Projection { note_number, bank })
}

pub fn invert_midi2(note_number: u8, channel: u8) -> Result<LatticePoint> {
    if note_number > 127 {
        return Err(MidiError::NoteOutOfRange);
    }
    let level = AccidentalBank::from_channel(channel)?.accidental_level();
    let low = 7 * level - 3;
    let high = 7 * level + 3;
    let mut recovered = None;
    for n_gen in low.max(MELO_GENERATOR_MIN)..=high.min(MELO_GENERATOR_MAX) {
        let numerator =
            i64::from(note_number) - 62_i64 - 7_i64 * i64::from(n_gen) + i64::from(level);
        if numerator % 12 != 0 {
            continue;
        }
        let n_per = i32::try_from(numerator / 12).map_err(|_| MidiError::InverseUndefined)?;
        if recovered.replace(LatticePoint::new(n_per, n_gen)).is_some() {
            return Err(MidiError::InverseUndefined);
        }
    }
    recovered.ok_or(MidiError::InverseUndefined)
}
