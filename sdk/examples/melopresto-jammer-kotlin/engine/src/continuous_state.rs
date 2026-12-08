// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Latest continuous performance state, independent of the ordered note queues.
//! The audio callback is the sole writer. Readers never wait for it, and a
//! bounded unsuccessful read simply leaves the previous state in use.

use melo_api::{DtTuningDto, ExpressionSnapshotDto};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

pub(crate) const VOICES: usize = 64;
const HEADER: usize = 11;
const WORDS: usize = HEADER + VOICES * 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VoicePitch {
    pub voice: u64,
    pub frequency_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ContinuousState {
    /// Publication revision, independent of tuning and note-event revisions.
    pub revision: u64,
    /// Last ordered event incorporated into this state.
    pub effective_sequence: u64,
    pub tuning: DtTuningDto,
    pub expression: ExpressionSnapshotDto,
    /// Kernel-resolved pitches combine tuning and Blue Axis exactly once.
    pub voices: [Option<VoicePitch>; VOICES],
}

pub(crate) struct ContinuousStateMailbox {
    sequence: AtomicU64,
    words: [AtomicU64; WORDS],
}

impl ContinuousStateMailbox {
    pub fn new() -> Self {
        Self { sequence: AtomicU64::new(0), words: std::array::from_fn(|_| AtomicU64::new(0)) }
    }

    /// Single writer; fixed stack storage, no allocation, lock or retry.
    pub fn publish(&self, state: &ContinuousState, tuning_revision:u64) {
        let mut words = [0; WORDS];
        words[0] = state.effective_sequence;
        words[10] = tuning_revision;
        for (slot, value) in words[1..6].iter_mut().zip([
            state.tuning.period_cents, state.tuning.generator_cents,
            state.tuning.reference_tone_hz, f64::from(state.tuning.tone_diamond_x), f64::from(state.tuning.tone_diamond_y),
        ]) { *slot = value.to_bits(); }
        for (slot, value) in words[6..10].iter_mut().zip([
            state.expression.arousal, state.expression.blue_axis,
            state.expression.motion_vibrato_intensity, state.expression.tremolo_intensity,
        ]) { *slot = u64::from(value.to_bits()); }
        for (slot, pitch) in state.voices.iter().enumerate() {
            if let Some(pitch) = pitch {
                words[HEADER + slot * 2] = pitch.voice;
                words[HEADER + slot * 2 + 1] = pitch.frequency_hz.to_bits();
            }
        }
        // Sequential consistency makes the version sandwich cover every
        // payload word even on ARM. All payload accesses are atomic too.
        self.sequence.fetch_add(1, SeqCst);
        for (slot, word) in self.words.iter().zip(words) { slot.store(word, SeqCst); }
        self.sequence.fetch_add(1, SeqCst);
    }

    pub fn revision(&self) -> u64 { self.sequence.load(SeqCst) / 2 }

    pub fn read(&self) -> Option<ContinuousState> {
        self.read_stated().map(|(_, state)|state)
    }

    /// Called with the audio callback stopped when replacing a prepared state.
    #[cfg(target_os="ios")]
    pub fn invalidate_stated(&self) { self.words[10].store(0, SeqCst); }

    pub fn read_stated(&self) -> Option<(u64, ContinuousState)> {
        for _ in 0..2 {
            let before = self.sequence.load(SeqCst);
            if before == 0 || before & 1 != 0 { continue; }
            let words = self.words.each_ref().map(|word| word.load(SeqCst));
            if before != self.sequence.load(SeqCst) { continue; }
            return Some((words[10], ContinuousState {
                revision: before / 2,
                effective_sequence: words[0],
                tuning: DtTuningDto {
                    period_cents: f64::from_bits(words[1]),
                    generator_cents: f64::from_bits(words[2]),
                    reference_tone_hz: f64::from_bits(words[3]),
                    tone_diamond_x: f64::from_bits(words[4]) as f32, tone_diamond_y: f64::from_bits(words[5]) as f32,
                },
                expression: ExpressionSnapshotDto {
                    arousal: f32::from_bits(words[6] as u32), blue_axis: f32::from_bits(words[7] as u32),
                    motion_vibrato_intensity: f32::from_bits(words[8] as u32), tremolo_intensity: f32::from_bits(words[9] as u32),
                },
                voices: std::array::from_fn(|slot| {
                    let voice = words[HEADER + slot * 2];
                    (voice != 0).then(|| VoicePitch { voice, frequency_hz: f64::from_bits(words[HEADER + slot * 2 + 1]) })
                }),
            }));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state(n: u64) -> ContinuousState {
        ContinuousState {
            revision: 0, effective_sequence: n,
            tuning: DtTuningDto { period_cents: 1200.0, generator_cents: n as f64, reference_tone_hz: 293.66, tone_diamond_x: 0.1, tone_diamond_y: -0.2 },
            expression: ExpressionSnapshotDto { arousal: 0.2, blue_axis: -0.4, motion_vibrato_intensity: 0.6, tremolo_intensity: 0.8 },
            voices: std::array::from_fn(|i| (i < 2).then_some(VoicePitch { voice: n + i as u64, frequency_hz: n as f64 })),
        }
    }
    #[test]
    fn snapshot_keeps_every_control_and_coalesces_without_an_event_queue() {
        let mailbox = ContinuousStateMailbox::new();
        assert!(mailbox.read().is_none());
        for n in 1..=1000 { mailbox.publish(&state(n), 1); }
        let mut wanted = state(1000); wanted.revision = 1000;
        assert_eq!(mailbox.read(), Some(wanted));
        assert_eq!(mailbox.read(), Some(wanted), "reading never consumes another output's state");
    }
    #[test]
    fn concurrent_reads_never_mix_revisions() {
        let mailbox = std::sync::Arc::new(ContinuousStateMailbox::new());
        let writer = mailbox.clone();
        let thread = std::thread::spawn(move || { for n in 1..=10_000 { writer.publish(&state(n), 1); } });
        for _ in 0..10_000 {
            if let Some(read) = mailbox.read() {
                let mut wanted = state(read.effective_sequence); wanted.revision = read.revision;
                assert_eq!(read, wanted);
            }
        }
        thread.join().unwrap();
        assert_eq!(mailbox.read().unwrap().effective_sequence, 10_000);
    }
}
