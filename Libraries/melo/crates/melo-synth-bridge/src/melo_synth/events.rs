// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The typed, sample-positioned event record of the C ABI (`MeloSynthEvent`
//! in `include/melo_synth_abi.h`). `#[repr(C)]`, 40 bytes, 8-byte aligned —
//! asserted at compile time here and with `static_assert` in the C++ shell.

/// Event kinds (mirror `MeloSynthEventKind`).
pub const EVENT_NOTE_ON: u32 = 1;
pub const EVENT_NOTE_OFF: u32 = 2;
pub const EVENT_NOTE_TUNING: u32 = 3;
pub const EVENT_NOTE_NPER: u32 = 4;
pub const EVENT_NOTE_NGEN: u32 = 5;
pub const EVENT_PARAM: u32 = 6;
pub const EVENT_ALL_NOTES_OFF: u32 = 7;
pub const EVENT_RESET: u32 = 8;

/// Frozen custom Note Expression type IDs (mirror the header).
pub const NOTE_EXPRESSION_NPER: u32 = melo_vst3::VST3_NOTE_EXPRESSION_NPER_TYPE_ID;
pub const NOTE_EXPRESSION_NGEN: u32 = melo_vst3::VST3_NOTE_EXPRESSION_NGEN_TYPE_ID;

/// VST3 `kTuningTypeID`: cents = 24000 · (normalized − 0.5).
pub use melo_vst3::VST3_TUNING_CENTS_PER_UNIT;

/// Largest event list applied in one sorted pass; longer lists are applied in
/// consecutive chunks (never dropped; see `MeloSynthProcessInfo::chunked_events`).
pub const MAX_EVENTS_PER_CHUNK: usize = 4096;

/// One event. Field order, sizes and offsets are part of the ABI.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub kind: u32,
    pub sample_offset: u32,
    pub note_id: i32,
    pub pitch: i32,
    pub channel: i32,
    pub param_id: u32,
    pub velocity: f32,
    pub tuning_cents: f32,
    pub value: f64,
}

const _: () = assert!(std::mem::size_of::<Event>() == 40);
const _: () = assert!(std::mem::align_of::<Event>() == 8);
const _: () = assert!(std::mem::offset_of!(Event, kind) == 0);
const _: () = assert!(std::mem::offset_of!(Event, sample_offset) == 4);
const _: () = assert!(std::mem::offset_of!(Event, note_id) == 8);
const _: () = assert!(std::mem::offset_of!(Event, pitch) == 12);
const _: () = assert!(std::mem::offset_of!(Event, channel) == 16);
const _: () = assert!(std::mem::offset_of!(Event, param_id) == 20);
const _: () = assert!(std::mem::offset_of!(Event, velocity) == 24);
const _: () = assert!(std::mem::offset_of!(Event, tuning_cents) == 28);
const _: () = assert!(std::mem::offset_of!(Event, value) == 32);

impl Event {
    pub const fn empty(kind: u32, sample_offset: u32) -> Self {
        Self {
            kind,
            sample_offset,
            note_id: -1,
            pitch: 0,
            channel: 0,
            param_id: 0,
            velocity: 0.0,
            tuning_cents: 0.0,
            value: 0.0,
        }
    }

    pub const fn note_on(
        offset: u32,
        note_id: i32,
        pitch: i32,
        tuning_cents: f32,
        velocity: f32,
    ) -> Self {
        Self {
            kind: EVENT_NOTE_ON,
            sample_offset: offset,
            note_id,
            pitch,
            channel: 0,
            param_id: 0,
            velocity,
            tuning_cents,
            value: 0.0,
        }
    }

    pub const fn note_off(offset: u32, note_id: i32, pitch: i32) -> Self {
        Self {
            kind: EVENT_NOTE_OFF,
            sample_offset: offset,
            note_id,
            pitch,
            channel: 0,
            param_id: 0,
            velocity: 0.0,
            tuning_cents: 0.0,
            value: 0.0,
        }
    }

    pub const fn note_tuning(offset: u32, note_id: i32, normalized: f64) -> Self {
        let mut e = Self::empty(EVENT_NOTE_TUNING, offset);
        e.note_id = note_id;
        e.value = normalized;
        e
    }

    pub const fn note_nper(offset: u32, note_id: i32, normalized: f64) -> Self {
        let mut e = Self::empty(EVENT_NOTE_NPER, offset);
        e.note_id = note_id;
        e.value = normalized;
        e
    }

    pub const fn note_ngen(offset: u32, note_id: i32, normalized: f64) -> Self {
        let mut e = Self::empty(EVENT_NOTE_NGEN, offset);
        e.note_id = note_id;
        e.value = normalized;
        e
    }

    pub const fn param(offset: u32, param_id: u32, normalized: f64) -> Self {
        let mut e = Self::empty(EVENT_PARAM, offset);
        e.param_id = param_id;
        e.value = normalized;
        e
    }

    pub const fn all_notes_off(offset: u32) -> Self {
        Self::empty(EVENT_ALL_NOTES_OFF, offset)
    }

    pub const fn reset(offset: u32) -> Self {
        Self::empty(EVENT_RESET, offset)
    }

    /// Same-offset application rank: Note Off / reset, parameter snapshot,
    /// Note On, identity expression, tuning expression.
    pub const fn rank(&self) -> u8 {
        match self.kind {
            EVENT_NOTE_OFF | EVENT_ALL_NOTES_OFF | EVENT_RESET => 0,
            EVENT_PARAM => 1,
            EVENT_NOTE_ON => 2,
            EVENT_NOTE_NPER | EVENT_NOTE_NGEN => 3,
            EVENT_NOTE_TUNING => 4,
            _ => 5,
        }
    }
}

/// VST3 `kTuningTypeID` normalized value → cents.
pub fn vst3_tuning_normalized_to_cents(normalized: f64) -> f64 {
    melo_vst3::vst3_tuning_normalized_to_cents(normalized)
}

/// Cents → VST3 `kTuningTypeID` normalized value.
pub fn cents_to_vst3_tuning_normalized(cents: f64) -> f64 {
    melo_vst3::cents_to_vst3_tuning_normalized(cents)
}

/// Transport decode of a VST3 Note On pitch: the host encoded the exact
/// frequency as the nearest key number plus the full residual cents
/// (`NoteOnEvent.pitch` + `NoteOnEvent.tuning`); this recovers it exactly.
/// A transport convention only — lattice identity travels separately and
/// nothing downstream treats the key number as pitch identity (NAM-001).
pub fn vst3_note_to_hz(pitch: i32, tuning_cents: f32) -> f64 {
    let semitones = f64::from(pitch - 69) + f64::from(tuning_cents) / 100.0;
    440.0 * (semitones / 12.0).exp2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_transport_decode_recovers_the_exact_frequency() {
        for &hz in &[
            16.35_f64,
            55.0,
            261.625_565,
            293.664_768,
            440.0,
            1234.5678,
            7040.0,
            12543.85,
        ] {
            let key_continuous = 69.0 + 12.0 * (hz / 440.0).log2();
            let key = key_continuous.round();
            let cents = (key_continuous - key) * 100.0;
            let back = vst3_note_to_hz(key as i32, cents as f32);
            let err_cents = 1200.0 * (back / hz).log2();
            assert!(
                err_cents.abs() < 1.0e-3,
                "{hz} Hz → {back} Hz ({err_cents} cents)"
            );
        }
    }

    #[test]
    fn tuning_mapping_is_the_vst3_convention() {
        assert_eq!(vst3_tuning_normalized_to_cents(0.5), 0.0);
        assert!((vst3_tuning_normalized_to_cents(1.0) - 12000.0).abs() < 1e-9);
        assert!((vst3_tuning_normalized_to_cents(0.0) + 12000.0).abs() < 1e-9);
        assert!((cents_to_vst3_tuning_normalized(100.0) - (0.5 + 100.0 / 24000.0)).abs() < 1e-15);
    }

    #[test]
    fn ranks_follow_the_deterministic_same_offset_order() {
        assert!(Event::note_off(0, 1, 60).rank() < Event::param(0, 0, 0.0).rank());
        assert!(Event::param(0, 0, 0.0).rank() < Event::note_on(0, 1, 60, 0.0, 1.0).rank());
        assert!(Event::note_on(0, 1, 60, 0.0, 1.0).rank() < Event::note_nper(0, 1, 0.5).rank());
        assert!(Event::note_nper(0, 1, 0.5).rank() < Event::note_tuning(0, 1, 0.5).rank());
        assert_eq!(Event::reset(0).rank(), Event::all_notes_off(0).rank());
    }
}
