// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Single audio-producer/control-consumer capture queue. No allocation or locks
//! in push/pop. Every field of each Kernel-accepted event is preserved.
use melo_api::{
    ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, LatticePointDto, SoundingPitchDto,
};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
const CAPACITY: usize = 256;
const WORDS: usize = 16;
pub(crate) struct CapturedEvent {
    pub event: ExportEventDto,
    pub captured_ns: u64,
    pub tuning: Option<melo_api::DtTuningDto>,
    pub preset_index: Option<u16>,
    /// For a tuning state reached by a key change: the whole periods and
    /// generators the Reference Pitch moved by.
    pub reference_interval: Option<(i16, i16)>,
}
pub(crate) struct PerformanceRing {
    cells: [[AtomicU64; WORDS]; CAPACITY],
    head: AtomicUsize,
    tail: AtomicUsize,
    pub overflow: AtomicBool,
}
fn pair(a: f32, b: f32) -> u64 {
    ((a.to_bits() as u64) << 32) | b.to_bits() as u64
}
impl PerformanceRing {
    pub fn new() -> Self {
        Self {
            cells: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            overflow: AtomicBool::new(false),
        }
    }
    pub fn push(&self, event: ExportEventDto, captured_ns: u64) -> bool {
        self.push_tuning(event,captured_ns,None)
    }
    pub fn push_tuning(&self,event:ExportEventDto,captured_ns:u64,tuning:Option<melo_api::DtTuningDto>)->bool {
        self.push_state(event, captured_ns, tuning, None, None)
    }
    /// A tuning state is reached by a prepared state (`preset_index`) or by a
    /// key change (`reference_interval`), never both; they share one word.
    pub fn push_state(&self,event:ExportEventDto,captured_ns:u64,tuning:Option<melo_api::DtTuningDto>,preset_index:Option<u16>,reference_interval:Option<(i16,i16)>)->bool {
        debug_assert!(preset_index.is_none() || reference_interval.is_none());
        let tail = self.tail.load(Ordering::Relaxed);
        let next = (tail + 1) % CAPACITY;
        if next == self.head.load(Ordering::Acquire) {
            self.overflow.store(true, Ordering::Release);
            return false;
        }
        let kind = match event.kind {
            ExportEventKindDto::NoteStart => 1,
            ExportEventKindDto::NoteEnd => 2,
            ExportEventKindDto::Expression => 3,
            ExportEventKindDto::Snapshot => 4,
            ExportEventKindDto::Reset => 5,
            ExportEventKindDto::Panic => 6,
        };
        let point = event
            .lattice
            .unwrap_or(LatticePointDto { nPer: 0, nGen: 0 });
        let mask = u64::from(event.voice_token.is_some())
            | u64::from(event.lattice.is_some()) << 1
            | u64::from(event.sounding_pitch.is_some()) << 2
            | u64::from(event.strength.is_some()) << 3
            | u64::from(event.expression.is_some()) << 4
            | u64::from(tuning.is_some()) << 5
            | u64::from(preset_index.is_some()) << 6
            | u64::from(reference_interval.is_some()) << 7;
        let fields = [
            kind,
            event.sequence,
            event.voice_token.unwrap_or(0),
            captured_ns,
            event.snapshot_revision,
            ((point.nPer as u32 as u64) << 32) | (point.nGen as u32 as u64),
            event.sounding_pitch.map_or(0, |p| p.frequency_hz.to_bits()),
            event.strength.unwrap_or(0.0).to_bits() as u64,
            event.expression.map_or(0, |e| pair(e.arousal, e.blue_axis)),
            event
                .expression
                .map_or(0, |e| pair(e.motion_vibrato_intensity, e.tremolo_intensity)),
            mask,
            tuning.map_or(0,|t|t.period_cents.to_bits()),
            tuning.map_or(0,|t|t.generator_cents.to_bits()),
            tuning.map_or(0,|t|t.reference_tone_hz.to_bits()),
            tuning.map_or(0,|t|pair(t.tone_diamond_x,t.tone_diamond_y)),
            match reference_interval {
                Some((n_per, n_gen)) => (u64::from(n_per as u16) << 16) | u64::from(n_gen as u16),
                None => preset_index.map_or(0, u64::from),
            },
        ];
        for (cell, value) in self.cells[tail].iter().zip(fields) {
            cell.store(value, Ordering::Relaxed);
        }
        self.tail.store(next, Ordering::Release);
        true
    }
    /// Whether an event is waiting to be popped.
    pub fn has_pending(&self) -> bool {
        self.head.load(Ordering::Acquire) != self.tail.load(Ordering::Acquire)
    }
    pub fn pop(&self) -> Option<CapturedEvent> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let v = self.cells[head]
            .each_ref()
            .map(|v| v.load(Ordering::Relaxed));
        self.head.store((head + 1) % CAPACITY, Ordering::Release);
        Some(CapturedEvent {
            captured_ns: v[3],
            preset_index: (v[10]&64!=0).then_some(v[15] as u16),
            reference_interval: (v[10]&128!=0).then_some(((v[15] >> 16) as u16 as i16, v[15] as u16 as i16)),
            tuning:(v[10]&32!=0).then_some(melo_api::DtTuningDto{period_cents:f64::from_bits(v[11]),generator_cents:f64::from_bits(v[12]),reference_tone_hz:f64::from_bits(v[13]),tone_diamond_x:f32::from_bits((v[14]>>32)as u32),tone_diamond_y:f32::from_bits(v[14]as u32)}),
            event: ExportEventDto {
                sequence: v[1],
                kind: match v[0] {
                    1 => ExportEventKindDto::NoteStart,
                    2 => ExportEventKindDto::NoteEnd,
                    3 => ExportEventKindDto::Expression,
                    4 => ExportEventKindDto::Snapshot,
                    5 => ExportEventKindDto::Reset,
                    _ => ExportEventKindDto::Panic,
                },
                voice_token: (v[10] & 1 != 0).then_some(v[2]),
                snapshot_revision: v[4],
                lattice: (v[10] & 2 != 0).then_some(LatticePointDto {
                    nPer: (v[5] >> 32) as u32 as i32,
                    nGen: v[5] as u32 as i32,
                }),
                sounding_pitch: (v[10] & 4 != 0).then_some(SoundingPitchDto {
                    frequency_hz: f64::from_bits(v[6]),
                }),
                strength: (v[10] & 8 != 0).then_some(f32::from_bits(v[7] as u32)),
                expression: (v[10] & 16 != 0).then_some(ExpressionSnapshotDto {
                    arousal: f32::from_bits((v[8] >> 32) as u32),
                    blue_axis: f32::from_bits(v[8] as u32),
                    motion_vibrato_intensity: f32::from_bits((v[9] >> 32) as u32),
                    tremolo_intensity: f32::from_bits(v[9] as u32),
                }),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captures_every_export_field_and_original_timestamp_without_substitution() {
        let ring = PerformanceRing::new();
        for kind in [
            ExportEventKindDto::NoteStart,
            ExportEventKindDto::NoteEnd,
            ExportEventKindDto::Expression,
            ExportEventKindDto::Snapshot,
            ExportEventKindDto::Reset,
            ExportEventKindDto::Panic,
        ] {
            let event = ExportEventDto {
                kind,
                sequence: 42,
                voice_token: Some(0),
                snapshot_revision: 9,
                lattice: Some(LatticePointDto { nPer: -9, nGen: 17 }),
                sounding_pitch: Some(SoundingPitchDto {
                    frequency_hz: 300.25,
                }),
                strength: Some(0.71),
                expression: Some(melo_api::ExpressionSnapshotDto {
                    arousal: 0.2,
                    blue_axis: 0.3,
                    motion_vibrato_intensity: 0.4,
                    tremolo_intensity: 0.5,
                }),
            };
            assert!(ring.push(event, 1_234_567_890));
            let captured = ring.pop().unwrap();
            assert_eq!(captured.captured_ns, 1_234_567_890);
            assert_eq!(captured.event, event);
        }
        assert!(ring.pop().is_none());
    }
    #[test]
    fn overflow_is_visible_and_never_overwrites_an_accepted_event() {
        let ring = PerformanceRing::new();
        let mut event = ExportEventDto {
            sequence: 1,
            kind: ExportEventKindDto::Panic,
            voice_token: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision: 1,
        };
        for sequence in 1..CAPACITY {
            event.sequence = sequence as u64;
            assert!(ring.push(event, sequence as u64));
        }
        assert!(!ring.push(event, 999));
        assert!(ring.overflow.load(Ordering::Acquire));
        for sequence in 1..CAPACITY {
            let item = ring.pop().unwrap();
            assert_eq!(item.event.sequence, sequence as u64);
            assert_eq!(item.captured_ns, sequence as u64);
        }
        assert!(ring.pop().is_none());
    }
}
