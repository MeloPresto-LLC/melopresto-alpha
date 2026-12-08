// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The test oscillator: a small polyphonic synth of plain oscillators with a
//! linear attack and release, and a cubic soft clip on the mix.
//!
//! Audio hosts use it to prove the path from a note event to the speaker
//! before a MeloPresto Sound instrument is loaded: the cpal desktop host in
//! `melo-synth-bridge` (feature `cpal`) and the example `render_wav`. It holds
//! no fact of the MeloPresto Music System, so it lives in the SDK (Software
//! Development Kit), not in the Kernel (`KERN-001`, `KERN-015`), and depends
//! on no Kernel crate. Frequencies are in hertz. The code came from `dt-synth`;
//! the test `same_samples` checks that it renders the samples it rendered there.

#![no_std]

use core::f32::consts::{PI, TAU};

/// Simultaneous voices; a note beyond this steals the oldest voice.
pub const VOICES: usize = 16;

/// Branch-based absolute value (`f32::abs` needs `std`).
#[inline]
fn fabs(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

/// Branch-based clamp (`f32::clamp` needs `std`).
#[inline]
fn fclamp(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Fast sine approximation of `sin(phase)` for `phase` in `[0, TAU)`.
///
/// Bhaskara-style parabola with the classic correction term (`P = 0.225`);
/// max absolute error ≈ 1.5e-3 (~−56 dB) — inaudible for a prototype, and
/// zero-dependency / `no_std`.
#[inline]
fn fast_sin(phase: f32) -> f32 {
    let x = if phase > PI { phase - TAU } else { phase };
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    let y = B * x + C * x * fabs(x);
    const P: f32 = 0.225;
    P * (y * fabs(y) - y) + y
}

/// Oscillator waveform. `Sine` is clean; the others are naive (aliasing) shapes
/// adequate for the prototype's test oscillator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// The behaviour every basic synthesis voice exposes.
pub trait Voice {
    fn note_on(&mut self, freq_hz: f32, velocity: f32);
    fn note_off(&mut self);
    fn is_active(&self) -> bool;
    fn tick(&mut self, sample_rate: f32) -> f32;
}

/// A single oscillator + linear attack/release envelope (the prototype's test tone).
#[derive(Debug, Clone, Copy)]
pub struct OscillatorVoice {
    waveform: Waveform,
    phase: f32,
    freq_hz: f32,
    level: f32,
    env: f32,
    gate: bool,
    attack_s: f32,
    release_s: f32,
    active: bool,
}

impl OscillatorVoice {
    pub const fn new() -> Self {
        Self {
            waveform: Waveform::Sine,
            phase: 0.0,
            freq_hz: 0.0,
            level: 0.0,
            env: 0.0,
            gate: false,
            attack_s: 0.005,
            release_s: 0.120,
            active: false,
        }
    }

    #[inline]
    fn osc(&self) -> f32 {
        let p = self.phase * (1.0 / TAU);
        match self.waveform {
            Waveform::Sine => fast_sin(self.phase),
            Waveform::Saw => 2.0 * p - 1.0,
            Waveform::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Waveform::Triangle => 4.0 * fabs(p - 0.5) - 1.0,
        }
    }
}

impl Default for OscillatorVoice {
    fn default() -> Self {
        Self::new()
    }
}

impl Voice for OscillatorVoice {
    fn note_on(&mut self, freq_hz: f32, velocity: f32) {
        self.freq_hz = freq_hz;
        self.level = fclamp(velocity, 0.0, 1.0);
        self.gate = true;
        self.active = true;
        self.phase = 0.0;
    }
    fn note_off(&mut self) {
        self.gate = false;
    }
    fn is_active(&self) -> bool {
        self.active
    }
    fn tick(&mut self, sample_rate: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let target = if self.gate { self.level } else { 0.0 };
        let time = if self.gate {
            self.attack_s
        } else {
            self.release_s
        };
        let step = if time <= 0.0 {
            1.0
        } else {
            1.0 / (time * sample_rate)
        };
        if self.env < target {
            self.env += step;
            if self.env > target {
                self.env = target;
            }
        } else if self.env > target {
            self.env -= step;
            if self.env < target {
                self.env = target;
            }
        }
        if !self.gate && self.env <= 0.0 {
            self.active = false;
            return 0.0;
        }
        let sample = self.osc() * self.env;
        self.phase += TAU * self.freq_hz / sample_rate;
        if self.phase >= TAU {
            self.phase -= TAU;
        }
        sample
    }
}

/// A minimal polyphonic test synth (sine/saw/etc. oscillators).
#[derive(Debug, Clone)]
pub struct Synth {
    voices: [OscillatorVoice; VOICES],
    steal_next: usize,
    master: f32,
    waveform: Waveform,
}

impl Synth {
    pub const fn new() -> Self {
        Self {
            voices: [OscillatorVoice::new(); VOICES],
            steal_next: 0,
            master: 0.2,
            waveform: Waveform::Sine,
        }
    }
    pub fn set_waveform(&mut self, waveform: Waveform) {
        self.waveform = waveform;
    }
    pub fn set_master(&mut self, gain: f32) {
        self.master = gain;
    }
    pub fn note_on(&mut self, freq_hz: f32, velocity: f32) -> usize {
        let idx = match self.voices.iter().position(|v| !v.is_active()) {
            Some(i) => i,
            None => {
                let i = self.steal_next;
                self.steal_next = (self.steal_next + 1) % VOICES;
                i
            }
        };
        self.voices[idx].waveform = self.waveform;
        self.voices[idx].note_on(freq_hz, velocity);
        idx
    }
    pub fn note_off(&mut self, index: usize) {
        if let Some(v) = self.voices.get_mut(index) {
            v.note_off();
        }
    }
    pub fn note_off_freq(&mut self, freq_hz: f32) {
        for v in &mut self.voices {
            if v.active && v.gate && fabs(v.freq_hz - freq_hz) < 0.01 {
                v.note_off();
            }
        }
    }
    pub fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.note_off();
        }
    }
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.is_active()).count()
    }
    #[inline]
    pub fn tick(&mut self, sample_rate: f32) -> f32 {
        let mut sum = 0.0;
        for v in &mut self.voices {
            sum += v.tick(sample_rate);
        }
        soft_clip(sum * self.master)
    }
    pub fn process(&mut self, out: &mut [f32], sample_rate: f32) {
        for s in out.iter_mut() {
            *s = self.tick(sample_rate);
        }
    }
}

impl Default for Synth {
    fn default() -> Self {
        Self::new()
    }
}

/// Cheap cubic soft clip with a hard backstop, keeping the mix inside `[-1, 1]`.
#[inline]
fn soft_clip(x: f32) -> f32 {
    if x <= -1.0 {
        -2.0 / 3.0
    } else if x >= 1.0 {
        2.0 / 3.0
    } else {
        x - (x * x * x) / 3.0
    }
}
