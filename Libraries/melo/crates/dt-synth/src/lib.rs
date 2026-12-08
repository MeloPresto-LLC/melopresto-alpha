//! `dt-synth` — the platform-agnostic real-time DSP core of the Kernel's sound production.
//!
//! **Thin-seam prototype tier** (per `Libraries.md` §3.1). This crate provides the
//! modal-synthesis pieces ([`Bank`], [`ModalVoice`]) that reproduce Dynamic Tonality
//! 2032's voice graph. (The test oscillator that audio hosts use for bring-up is the
//! SDK crate `melo-test-oscillator`, not part of the Kernel.) Whatever audio output
//! drives `tick()`, the DSP is the same: the crate does no audio input or output.
//!
//! ## Boundary discipline (per `Libraries.md` §1.3)
//! This crate sees only **frequency in Hz** (plus DSP control values). It carries no lattice
//! vectors, no cents, no tunings: pitch and resonator modes arrive already in Hz from
//! `melo-sound`, where the lattice→cents→Hz chain lives. Hz-only is what keeps it `no_std`.
//!
//! ## Exact port
//! [`Bank`]/[`ModalVoice`] are a faithful no_std implementation of the 2032 modal voice graph.
//! The resonators~ filter is CNMAT-exact (`a1 = g·sinω·(1-r)`); the body
//! and reverb are GLOBAL, applied once to the summed voices by `melo-sound::ModalEngine`,
//! exactly as 2032's main patch (`poly~ -> *~0.5 -> p Body -> "Reverb and Level"`).
//!
//! ## `no_std`
//! `#![no_std]` in normal builds; links `std` only under `cargo test`. Trig/exp at setup go
//! through the `xm` module (libm under the default `exact` feature). The crate avoids all
//! `std`-only `f32` methods (`abs`, `max`, `clamp`, `sin`, `powf`, …) so it builds freestanding.

#![cfg_attr(not(test), no_std)]

use core::f32::consts::{PI, TAU};

/// Maximum simultaneous voices. Polyphony beyond this steals the oldest voice.
pub const MAX_VOICES: usize = 16;

/// Branch-based absolute value (avoids `f32::abs`, which is `std`-only).
#[inline]
fn fabs(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

/// Branch-based max/clamp (avoid `std`-only `f32::max`/`f32::clamp`).
#[inline]
fn fmax(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}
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

/// Coefficient/setup math. With the default `exact` feature this uses libm to match
/// CNMAT/2032; otherwise the zero-dependency approximations. Used for note-on setup and the
/// control-rate vibrato retune — never unconditionally in the per-sample loop.
#[cfg(feature = "exact")]
mod xm {
    #[inline]
    pub fn sin(x: f32) -> f32 {
        libm::sinf(x)
    }
    #[inline]
    pub fn cos(x: f32) -> f32 {
        libm::cosf(x)
    }
    #[inline]
    pub fn exp(x: f32) -> f32 {
        libm::expf(x)
    }
    #[inline]
    pub fn sqrt(x: f32) -> f32 {
        libm::sqrtf(x)
    }
}
#[cfg(not(feature = "exact"))]
mod xm {
    /// Coefficient-grade sin/cos: quadrant range reduction + Taylor in f64 core
    /// arithmetic (no libm, `no_std`-clean). A Bhaskara sine approximation is fine for
    /// waveforms/LFOs (~1.5e-3 abs error) but out of its valid domain for biquad
    /// pole placement: at small pole angles ω an absolute cos error of ~4e-5
    /// rivals the whole 1−cos(ω) ≈ ω²/2 term, detuning sub-Hz-bandwidth
    /// resonators by several percent of frequency.
    fn sincos(x: f32) -> (f32, f32) {
        let x = x as f64;
        // floor() is std-only; cast-truncate then adjust (angles here are < a few TAU).
        let v = x * core::f64::consts::FRAC_2_PI + 0.5;
        let mut q = v as i64;
        if q as f64 > v {
            q -= 1;
        }
        let r = x - q as f64 * core::f64::consts::FRAC_PI_2;
        let r2 = r * r;
        let s = r * (1.0 - r2 / 6.0 * (1.0 - r2 / 20.0 * (1.0 - r2 / 42.0)));
        let c = 1.0 - r2 / 2.0 * (1.0 - r2 / 12.0 * (1.0 - r2 / 30.0 * (1.0 - r2 / 56.0)));
        match q.rem_euclid(4) {
            0 => (s as f32, c as f32),
            1 => (c as f32, -s as f32),
            2 => (-s as f32, -c as f32),
            _ => (-c as f32, s as f32),
        }
    }
    #[inline]
    pub fn sin(x: f32) -> f32 {
        sincos(x).0
    }
    #[inline]
    pub fn cos(x: f32) -> f32 {
        sincos(x).1
    }
    #[inline]
    pub fn exp(x: f32) -> f32 {
        // exp(x) ≈ 1 + x for the small exponents here (exact path uses libm)
        1.0 + x
    }
    #[inline]
    pub fn sqrt(x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        let mut y = if x < 1.0 { 1.0 } else { x };
        y = 0.5 * (y + x / y);
        y = 0.5 * (y + x / y);
        y = 0.5 * (y + x / y);
        y
    }
}

// ===========================================================================
// Modal synthesis — the exact 2032 voice graph.
// ===========================================================================

/// One resonant mode: centre frequency (Hz), linear gain, decay RATE in Hz.
/// CNMAT convention: amplitude envelope `amp(t) = gain · e^(-rate·t)`.
#[derive(Debug, Clone, Copy)]
pub struct ResonatorMode {
    pub freq_hz: f32,
    pub gain: f32,
    pub rate_hz: f32,
    pub osc_amp: f32,
    pub shimmer_depth: f32,
    pub shimmer_rate_hz: f32,
    pub shimmer_phase: f32,
    pub jitter_depth: f32,
    pub jitter_rate_hz: f32,
    pub jitter_phase: f32,
}

impl ResonatorMode {
    pub const fn silent() -> Self {
        Self {
            freq_hz: 0.0,
            gain: 0.0,
            rate_hz: 10.0,
            osc_amp: 0.0,
            shimmer_depth: 0.0,
            shimmer_rate_hz: 0.0,
            shimmer_phase: 0.0,
            jitter_depth: 0.0,
            jitter_rate_hz: 0.0,
            jitter_phase: 0.0,
        }
    }
}

fn wrap_phase(value: f32) -> f32 {
    let wrapped = value % TAU;
    if wrapped < 0.0 {
        wrapped + TAU
    } else {
        wrapped
    }
}

/// Capacities: 41 original string partials — the full 2032 partial-index table out to
/// partial 64 — up to 128 arousal-expanded string modes, and up to 64 body modes.
pub const MAX_STR: usize = 41;
pub const MAX_MODES: usize = 128;
pub const MAX_BODY: usize = 64;

#[inline]
fn mode_freq_matches(a: f32, b: f32) -> bool {
    fabs(a - b) <= fmax(0.001, fmax(a, b) * 1.0e-6)
}

/// Looser match for a retuned series: `a` is an old mode frequency already
/// scaled by the bend ratio, `b` the new mode frequency; partials of one
/// series scale together, so residual differences come only from per-partial
/// tempering/arousal nudges, far below the spacing of adjacent partials.
fn mode_freq_matches_retuned(a: f32, b: f32) -> bool {
    fabs(a - b) <= fmax(0.001, fmax(a, b) * 5.0e-3)
}

/// A parallel bank of CNMAT `resonators~`, fixed capacity `N`.
///
/// Per mode: `r = exp(-rate/sr)`, `ω = 2πf/sr`, feedback `a1 = 2r·cosω`, `a2 = r²`, input
/// gain `b0 = g·sinω·(1-r)` (the documented "conservative signal-input" scaling). Supports a
/// control-rate vibrato retune (`mult` scales every ω) and a note-off rate bump.
#[derive(Debug, Clone)]
pub struct Bank<const N: usize> {
    a1: [f32; N],
    a2: [f32; N],
    b0: [f32; N],
    y1: [f32; N],
    y2: [f32; N],
    g: [f32; N],
    base_g: [f32; N],
    r: [f32; N],
    w0: [f32; N],
    base_rate: [f32; N],
    drive_amp: [f32; N],
    base_drive_amp: [f32; N],
    shimmer_depth: [f32; N],
    shimmer_rate: [f32; N],
    shimmer_phase: [f32; N],
    jitter_depth: [f32; N],
    jitter_rate: [f32; N],
    jitter_phase: [f32; N],
    n: usize,
    sr: f32,
    mult: f32,
}

impl<const N: usize> Bank<N> {
    pub const fn new() -> Self {
        Self {
            a1: [0.0; N],
            a2: [0.0; N],
            b0: [0.0; N],
            y1: [0.0; N],
            y2: [0.0; N],
            g: [0.0; N],
            base_g: [0.0; N],
            r: [0.0; N],
            w0: [0.0; N],
            base_rate: [0.0; N],
            drive_amp: [0.0; N],
            base_drive_amp: [0.0; N],
            shimmer_depth: [0.0; N],
            shimmer_rate: [0.0; N],
            shimmer_phase: [0.0; N],
            jitter_depth: [0.0; N],
            jitter_rate: [0.0; N],
            jitter_phase: [0.0; N],
            n: 0,
            sr: 48_000.0,
            mult: 1.0,
        }
    }

    /// Load up to `N` modes and reset state.
    pub fn load(&mut self, modes: &[ResonatorMode], sr: f32) {
        self.sr = sr;
        self.mult = 1.0;
        self.n = if modes.len() > N { N } else { modes.len() };
        for i in 0..self.n {
            self.base_g[i] = modes[i].gain;
            self.g[i] = modes[i].gain;
            self.w0[i] = TAU * modes[i].freq_hz / sr;
            self.base_rate[i] = modes[i].rate_hz;
            self.base_drive_amp[i] = mode_drive_amp(&modes[i], i);
            self.drive_amp[i] = self.base_drive_amp[i];
            self.shimmer_depth[i] = fclamp(modes[i].shimmer_depth, 0.0, 0.95);
            self.shimmer_rate[i] = fmax(0.0, modes[i].shimmer_rate_hz);
            self.shimmer_phase[i] = wrap_phase(modes[i].shimmer_phase);
            self.jitter_depth[i] = fclamp(modes[i].jitter_depth, 0.0, 0.45);
            self.jitter_rate[i] = fmax(0.0, modes[i].jitter_rate_hz);
            self.jitter_phase[i] = wrap_phase(modes[i].jitter_phase);
            self.y1[i] = 0.0;
            self.y2[i] = 0.0;
            self.set_rate(i, modes[i].rate_hz);
        }
    }

    /// Zero the resonator delay state (`y1`/`y2`) of every mode without
    /// touching coefficients, gains or activity: the hard-reset / panic path
    /// (silence now, same modes). No allocation.
    pub fn clear_state(&mut self) {
        let mut i = 0;
        while i < N {
            self.y1[i] = 0.0;
            self.y2[i] = 0.0;
            i += 1;
        }
    }

    /// Replace mode frequencies/gains/rates while preserving resonator delay state.
    ///
    /// This is the control-rate live-edit path. It keeps existing `y1/y2` energy for
    /// overlapping modes, clears newly-created or removed mode slots, and preserves
    /// the current vibrato multiplier.
    pub fn update_modes_preserve_state(&mut self, modes: &[ResonatorMode], sr: f32) {
        let old_n = self.n;
        let old_sr = self.sr;
        let old_g = self.base_g;
        let old_drive_amp = self.base_drive_amp;
        let old_w0 = self.w0;
        let old_y1 = self.y1;
        let old_y2 = self.y2;
        let old_shimmer_phase = self.shimmer_phase;
        let old_jitter_phase = self.jitter_phase;
        self.sr = sr;
        self.n = if modes.len() > N { N } else { modes.len() };
        let match_by_frequency = old_n != self.n;
        // Decide which old mode (if any) each new mode inherits state from.
        // Same count: positional. Different count: exact frequency match
        // (topology edits — flankers/doppelgangers appearing or vanishing
        // around unchanged hosts). If the count changed *and* nothing matches
        // exactly, the modes were retuned at the same time (a live bend that
        // moved partials across the Nyquist cap, so the series shortened or
        // lengthened): match each new mode to the old mode at the same
        // frequency ratio instead, using the lowest modes as the reference,
        // so the ringing energy follows the bend rather than being dropped.
        let mut matched: [Option<usize>; N] = [None; N];
        let mut used_old = [false; N];
        let mut exact_matches = 0usize;
        if match_by_frequency {
            for i in 0..self.n {
                for j in 0..old_n {
                    let old_freq = old_w0[j] * old_sr / TAU;
                    if !used_old[j] && mode_freq_matches(old_freq, modes[i].freq_hz) {
                        used_old[j] = true;
                        matched[i] = Some(j);
                        exact_matches += 1;
                        break;
                    }
                }
            }
            if exact_matches == 0 && old_n > 0 && self.n > 0 {
                let old_f0 = old_w0[0] * old_sr / TAU;
                if old_f0 > 0.0 && modes[0].freq_hz > 0.0 {
                    let ratio = modes[0].freq_hz / old_f0;
                    for i in 0..self.n {
                        for j in 0..old_n {
                            let scaled = old_w0[j] * old_sr / TAU * ratio;
                            if !used_old[j] && mode_freq_matches_retuned(scaled, modes[i].freq_hz) {
                                used_old[j] = true;
                                matched[i] = Some(j);
                                break;
                            }
                        }
                    }
                }
            }
        } else {
            let common = if old_n < self.n { old_n } else { self.n };
            for (i, slot) in matched.iter_mut().enumerate().take(common) {
                *slot = Some(i);
            }
        }
        for i in 0..self.n {
            let matched_old = matched[i];
            let old_gain = matched_old.map(|j| fabs(old_g[j])).unwrap_or(0.0);
            let new_gain = fabs(modes[i].gain);
            let old_drive = matched_old.map(|j| old_drive_amp[j]).unwrap_or(0.0);
            let new_drive = mode_drive_amp(&modes[i], i);
            let old_effective_gain = old_gain * old_drive.max(1.0e-9);
            let new_effective_gain = new_gain * new_drive.max(1.0e-9);
            self.base_g[i] = modes[i].gain;
            self.g[i] = modes[i].gain;
            self.w0[i] = TAU * modes[i].freq_hz / sr;
            self.base_rate[i] = modes[i].rate_hz;
            self.base_drive_amp[i] = new_drive;
            self.drive_amp[i] = new_drive;
            self.shimmer_depth[i] = fclamp(modes[i].shimmer_depth, 0.0, 0.95);
            self.shimmer_rate[i] = fmax(0.0, modes[i].shimmer_rate_hz);
            self.shimmer_phase[i] = matched_old
                .map(|j| old_shimmer_phase[j])
                .unwrap_or(wrap_phase(modes[i].shimmer_phase));
            self.jitter_depth[i] = fclamp(modes[i].jitter_depth, 0.0, 0.45);
            self.jitter_rate[i] = fmax(0.0, modes[i].jitter_rate_hz);
            self.jitter_phase[i] = matched_old
                .map(|j| old_jitter_phase[j])
                .unwrap_or(wrap_phase(modes[i].jitter_phase));
            if let Some(j) = matched_old {
                self.y1[i] = old_y1[j];
                self.y2[i] = old_y2[j];
                if new_effective_gain < old_effective_gain {
                    self.scale_preserved_state(i, old_effective_gain, new_effective_gain);
                }
            } else {
                self.y1[i] = 0.0;
                self.y2[i] = 0.0;
            }
            self.set_rate(i, modes[i].rate_hz);
        }
        for i in self.n..N {
            self.y1[i] = 0.0;
            self.y2[i] = 0.0;
            self.drive_amp[i] = 0.0;
            self.base_drive_amp[i] = 0.0;
            self.base_g[i] = 0.0;
            self.shimmer_depth[i] = 0.0;
            self.jitter_depth[i] = 0.0;
        }
    }

    fn scale_preserved_state(&mut self, i: usize, old_gain: f32, new_gain: f32) {
        if old_gain <= 1.0e-9 {
            return;
        }
        let ratio = fclamp(new_gain / old_gain, 0.0, 1.0);
        let scale = ratio * ratio;
        self.y1[i] *= scale;
        self.y2[i] *= scale;
    }

    fn set_rate(&mut self, i: usize, rate: f32) {
        let mut r = xm::exp(-rate / self.sr);
        if r > 0.999_999_5 {
            r = 0.999_999_5;
        } else if r < 0.0 {
            r = 0.0;
        }
        self.r[i] = r;
        self.coef(i);
    }

    fn coef(&mut self, i: usize) {
        self.coef_with(i, self.w0[i] * self.mult, self.g[i]);
    }

    fn coef_with(&mut self, i: usize, w: f32, gain: f32) {
        let r = self.r[i];
        self.a1[i] = 2.0 * r * xm::cos(w);
        self.a2[i] = r * r;
        self.b0[i] = gain * xm::sin(w) * (1.0 - r);
    }

    /// Vibrato: scale every mode's ω by `mult` (recompute coefficients).
    pub fn retune(&mut self, mult: f32) {
        self.mult = mult;
        for i in 0..self.n {
            self.coef(i);
        }
    }

    /// Note-off: 2032 re-sends the resonators~ message with rate → rate+add **and**
    /// gain → gains/(rate+add). Our `g` already holds gains/rate, so scale it by
    /// rate/(rate+add) — keeping `g·rate` (= StringGains) invariant — then bump the rate.
    pub fn bump(&mut self, add: f32) {
        for i in 0..self.n {
            let br = self.base_rate[i];
            if br + add > 0.0 {
                self.base_g[i] *= br / (br + add);
                self.g[i] *= br / (br + add);
            }
            self.set_rate(i, br + add);
        }
    }

    fn advance_activity(&mut self, i: usize) {
        let shimmer_active = self.shimmer_depth[i] > 1.0e-6 && self.shimmer_rate[i] > 0.0;
        let jitter_active = self.jitter_depth[i] > 1.0e-6 && self.jitter_rate[i] > 0.0;
        if !shimmer_active && !jitter_active {
            return;
        }
        let mut gain = self.base_g[i];
        if shimmer_active {
            let lfo = xm::sin(self.shimmer_phase[i]);
            let scale = fmax(0.0, 1.0 + self.shimmer_depth[i] * lfo);
            gain *= scale;
            self.g[i] = gain;
            self.drive_amp[i] = self.base_drive_amp[i] * scale;
            self.shimmer_phase[i] =
                wrap_phase(self.shimmer_phase[i] + TAU * self.shimmer_rate[i] / self.sr);
        }
        let mut w = self.w0[i] * self.mult;
        if jitter_active {
            let lfo = xm::sin(self.jitter_phase[i]);
            let scale = fclamp(
                1.0 + self.jitter_depth[i] * lfo,
                0.01,
                0.98 * PI / self.w0[i],
            );
            w = self.w0[i] * self.mult * scale;
            self.jitter_phase[i] =
                wrap_phase(self.jitter_phase[i] + TAU * self.jitter_rate[i] / self.sr);
        }
        self.coef_with(i, w, gain);
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let mut acc = 0.0;
        for i in 0..self.n {
            self.advance_activity(i);
            let y = self.b0[i] * x + self.a1[i] * self.y1[i] - self.a2[i] * self.y2[i];
            self.y2[i] = self.y1[i];
            self.y1[i] = y;
            acc += self.y1[i];
        }
        acc
    }
}

fn mode_drive_amp(mode: &ResonatorMode, index: usize) -> f32 {
    if mode.osc_amp.is_finite() {
        fmax(0.0, mode.osc_amp)
    } else {
        2.0 / (index as f32 + 1.0)
    }
}

impl<const N: usize> Default for Bank<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Max `adsr~`: linear A/D/R segments, sustain level; peaks at 1 (caller scales by velocity).
#[derive(Debug, Clone, Copy)]
struct Adsr {
    a_inc: f32,
    d_inc: f32,
    sus: f32,
    r_inc: f32,
    level: f32,
    rel_start: f32,
    rel_t: f32,
    state: u8,
}

impl Adsr {
    fn new(a_ms: f32, d_ms: f32, sus: f32, r_ms: f32, sr: f32) -> Self {
        Self {
            a_inc: 1.0 / fmax(1.0, a_ms * sr / 1000.0),
            d_inc: 1.0 / fmax(1.0, d_ms * sr / 1000.0),
            sus,
            r_inc: 1.0 / fmax(1.0, r_ms * sr / 1000.0),
            level: 0.0,
            rel_start: sus,
            rel_t: 0.0,
            state: 1,
        }
    }
    fn release(&mut self) {
        self.rel_start = self.level;
        self.state = 4;
        self.rel_t = 0.0;
    }
    fn retarget(&mut self, a_ms: f32, d_ms: f32, sus: f32, r_ms: f32, sr: f32) {
        self.a_inc = 1.0 / fmax(1.0, a_ms * sr / 1000.0);
        self.d_inc = 1.0 / fmax(1.0, d_ms * sr / 1000.0);
        self.sus = sus;
        self.r_inc = 1.0 / fmax(1.0, r_ms * sr / 1000.0);
        if self.state == 3 && self.level > self.sus {
            self.level = self.sus;
        }
    }
    fn tick(&mut self) -> f32 {
        match self.state {
            1 => {
                self.level += self.a_inc;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.state = 2;
                }
            }
            2 => {
                self.level -= self.d_inc * (1.0 - self.sus);
                if self.level <= self.sus {
                    self.level = self.sus;
                    self.state = 3;
                }
            }
            4 => {
                self.rel_t += self.r_inc;
                self.level = self.rel_start * (1.0 - self.rel_t);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.state = 5;
                }
            }
            _ => {}
        }
        self.level
    }
}

/// Resolve a 2032 ADSR list to engine units. The list carries sustain as a
/// 0..200 slider value, converted to linear by 2032's `p format`
/// (`sustain × 0.005`, so a 100 slider → 0.5). Every number is stated by the
/// caller; an all-zero list is four zeros.
#[inline]
fn adsr_resolve(a: [f32; 4]) -> [f32; 4] {
    [a[0], a[1], a[2] * 0.005, a[3]]
}

/// Per-instrument exciter/vibrato controls handed to [`ModalVoice::start`].
/// (Synthesis controls only — no tuning/lattice, per the boundary discipline.)
#[derive(Debug, Clone, Copy)]
pub struct VoiceParams {
    /// 0 = impact (p Imp), 1 = continuous (p Bow), 2 = live mic (host-supplied input).
    pub exciter: u8,
    pub impact_hardness: f32,
    /// ContinuousFade, 0..100.
    pub cont_fade: f32,
    pub noise_cf: f32,
    pub noise_q: f32,
    /// Mic (live-input) level for `exciter == 2` (2032 `s mic`); unity = 1.0.
    pub mic: f32,
    /// Bow/noise ADSR `[attack_ms, decay_ms, sustain_slider_0..200, release_ms]`.
    /// `sustain_slider` is scaled to linear by 2032's `p format` (× 0.005).
    pub bow_adsr: [f32; 4],
    pub noise_adsr: [f32; 4],
    pub note_off_decay: f32,
    pub vib_amount: f32,
    pub vib_attack_ms: f32,
}

const CONTINUOUS_NOISE_GAIN: f32 = 0.01;

/// A single 2032 voice: exciter → string `resonators~`. Body and reverb are global (engine).
#[derive(Debug, Clone)]
pub struct ModalVoice {
    str_bank: Bank<MAX_MODES>,
    vd: f32,
    exciter: u8,
    mic: f32,    // p Mic live-input level (exciter 2)
    ext_in: f32, // host-supplied audio sample for the current tick (exciter 2)
    sr: f32,
    cnt: u32,
    idle: u32,
    active: bool,
    gate: bool,
    releasing: bool,
    note_off_decay: f32,
    // impact (p Imp)
    click_len: u32,
    click_amp: f32,
    // bow (p Bow): oscbank + reson~ noise
    cont_fade: f32,
    n_osc: usize,
    osc_ph: [u32; MAX_MODES], // 32-bit fixed-point phase (index = ph >> shift)
    osc_inc: [u32; MAX_MODES], // phase increment = freq/sr * 2^32
    osc_amp: [f32; MAX_MODES],
    osc_f0: [f32; MAX_MODES],
    osc_shimmer_depth: [f32; MAX_MODES],
    osc_shimmer_rate: [f32; MAX_MODES],
    osc_shimmer_phase: [f32; MAX_MODES],
    bow_env: Adsr,
    nz_env: Adsr,
    rs_a0: f32,
    rs_r2: f32,
    rs_b1: f32,
    rs_x1: f32,
    rs_x2: f32,
    rs_y1: f32,
    rs_y2: f32,
    pb: [f32; 7],
    rng: u32,
    // vibrato (p Vibrato)
    vib_amt: f32,
    vib_att: f32,
    vib_t: u32,
}

impl ModalVoice {
    pub const fn new() -> Self {
        Self {
            str_bank: Bank::new(),
            vd: 0.0,
            exciter: 0,
            mic: 1.0,
            ext_in: 0.0,
            sr: 48_000.0,
            cnt: 0,
            idle: 0,
            active: false,
            gate: false,
            releasing: false,
            note_off_decay: 10.0,
            click_len: 2,
            click_amp: 0.0,
            cont_fade: 0.0,
            n_osc: 0,
            osc_ph: [0; MAX_MODES],
            osc_inc: [0; MAX_MODES],
            osc_amp: [0.0; MAX_MODES],
            osc_f0: [0.0; MAX_MODES],
            osc_shimmer_depth: [0.0; MAX_MODES],
            osc_shimmer_rate: [0.0; MAX_MODES],
            osc_shimmer_phase: [0.0; MAX_MODES],
            bow_env: Adsr {
                a_inc: 1.0,
                d_inc: 1.0,
                sus: 0.7,
                r_inc: 1.0,
                level: 0.0,
                rel_start: 0.7,
                rel_t: 0.0,
                state: 1,
            },
            nz_env: Adsr {
                a_inc: 1.0,
                d_inc: 1.0,
                sus: 0.7,
                r_inc: 1.0,
                level: 0.0,
                rel_start: 0.7,
                rel_t: 0.0,
                state: 1,
            },
            rs_a0: 0.0,
            rs_r2: 0.0,
            rs_b1: 0.0,
            rs_x1: 0.0,
            rs_x2: 0.0,
            rs_y1: 0.0,
            rs_y2: 0.0,
            pb: [0.0; 7],
            rng: 0x9E37_79B9,
            vib_amt: 0.0,
            vib_att: 1.0,
            vib_t: 0,
        }
    }

    /// Configure the string bank + exciter and strike the voice.
    pub fn start(&mut self, str_modes: &[ResonatorMode], p: &VoiceParams, sr: f32, velocity: f32) {
        self.sr = sr;
        self.exciter = p.exciter;
        self.mic = p.mic;
        self.ext_in = 0.0;
        self.cnt = 0;
        self.idle = 0;
        self.active = true;
        self.gate = true;
        self.releasing = false;
        self.vd = fclamp(velocity, 0.0, 1.0) * 127.0 * 0.0079;

        self.str_bank.load(str_modes, sr);
        self.note_off_decay = p.note_off_decay;

        // p Imp: raised-cosine click, length ≈ hd ms (two cos cycles), amp vd*(100 + 105/hd)
        let hd = p.impact_hardness * p.impact_hardness * 0.00025 + 0.1;
        let cl = (hd * sr / 1000.0 + 0.5) as u32;
        self.click_len = if cl < 2 { 2 } else { cl };
        self.click_amp = self.vd * (100.0 + 105.0 / hd);

        // p Bow: oscbank (partials at string freqs, amp 2/n) + pink->reson~, by contfade
        self.cont_fade = fclamp(p.cont_fade / 100.0, 0.0, 1.0);
        let no = if str_modes.len() > MAX_MODES {
            MAX_MODES
        } else {
            str_modes.len()
        };
        self.n_osc = no;
        for i in 0..no {
            self.osc_f0[i] = str_modes[i].freq_hz;
            self.osc_inc[i] = (str_modes[i].freq_hz / sr * 4_294_967_296.0) as u32; // freq/sr * 2^32
            self.osc_ph[i] = 0;
            self.osc_amp[i] = mode_drive_amp(&str_modes[i], i);
            self.osc_shimmer_depth[i] = fclamp(str_modes[i].shimmer_depth, 0.0, 0.95);
            self.osc_shimmer_rate[i] = fmax(0.0, str_modes[i].shimmer_rate_hz);
            self.osc_shimmer_phase[i] = wrap_phase(str_modes[i].shimmer_phase);
        }
        let bw = adsr_resolve(p.bow_adsr);
        let nzv = adsr_resolve(p.noise_adsr);
        self.bow_env = Adsr::new(bw[0], bw[1], bw[2], bw[3], sr);
        self.nz_env = Adsr::new(nzv[0], nzv[1], nzv[2], nzv[3], sr);

        self.retarget_noise_resonator(p, sr);
        self.rs_x1 = 0.0;
        self.rs_x2 = 0.0;
        self.rs_y1 = 0.0;
        self.rs_y2 = 0.0;
        self.pb = [0.0; 7];

        self.vib_amt = p.vib_amount;
        self.vib_att = fmax(1.0, p.vib_attack_ms * sr / 1000.0);
        self.vib_t = 0;
        if self.rng == 0 {
            self.rng = 0x9E37_79B9;
        }
    }

    fn retarget_noise_resonator(&mut self, p: &VoiceParams, sr: f32) {
        // reson~ (Smith-Angell): a0 = noiseq*100+250, cf = noisecf, Q = noiseq.
        // Coefficients are safe to retarget without clearing the filter history.
        let q = fmax(0.01, p.noise_q);
        let cf = fclamp(p.noise_cf, 20.0, 0.45 * sr);
        let mut rr = xm::exp(-PI * (cf / q) / sr);
        if rr > 0.999_999_5 {
            rr = 0.999_999_5;
        } else if rr < 0.0 {
            rr = 0.0;
        }
        self.rs_a0 = q * 100.0 + 250.0;
        self.rs_r2 = rr * rr;
        self.rs_b1 = 2.0 * rr * xm::cos(TAU * cf / sr);
    }

    /// Update active voice parameters without restarting the note.
    pub fn update_modes(&mut self, str_modes: &[ResonatorMode], p: &VoiceParams, sr: f32) {
        self.sr = sr;
        self.mic = p.mic;
        self.note_off_decay = p.note_off_decay;
        self.vib_amt = p.vib_amount;
        self.vib_att = fmax(1.0, p.vib_attack_ms * sr / 1000.0);
        self.cont_fade = fclamp(p.cont_fade / 100.0, 0.0, 1.0);
        if p.vib_amount == 0.0 {
            self.str_bank.retune(1.0);
        }
        self.str_bank.update_modes_preserve_state(str_modes, sr);
        self.retarget_noise_resonator(p, sr);
        let bw = adsr_resolve(p.bow_adsr);
        let nzv = adsr_resolve(p.noise_adsr);
        self.bow_env.retarget(bw[0], bw[1], bw[2], bw[3], sr);
        self.nz_env.retarget(nzv[0], nzv[1], nzv[2], nzv[3], sr);

        let old_n = self.n_osc;
        let old_osc_f0 = self.osc_f0;
        let old_osc_ph = self.osc_ph;
        let old_osc_shimmer_phase = self.osc_shimmer_phase;
        let no = if str_modes.len() > MAX_MODES {
            MAX_MODES
        } else {
            str_modes.len()
        };
        self.n_osc = no;
        let match_osc_by_frequency = old_n != no;
        let mut used_old_osc = [false; MAX_MODES];
        for i in 0..no {
            let matched_old = if match_osc_by_frequency {
                let mut found = None;
                for j in 0..old_n {
                    if !used_old_osc[j] && mode_freq_matches(old_osc_f0[j], str_modes[i].freq_hz) {
                        used_old_osc[j] = true;
                        found = Some(j);
                        break;
                    }
                }
                found
            } else if i < old_n {
                Some(i)
            } else {
                None
            };
            self.osc_f0[i] = str_modes[i].freq_hz;
            self.osc_inc[i] = (str_modes[i].freq_hz / sr * 4_294_967_296.0) as u32;
            self.osc_ph[i] = matched_old.map(|j| old_osc_ph[j]).unwrap_or(0);
            self.osc_amp[i] = mode_drive_amp(&str_modes[i], i);
            self.osc_shimmer_depth[i] = fclamp(str_modes[i].shimmer_depth, 0.0, 0.95);
            self.osc_shimmer_rate[i] = fmax(0.0, str_modes[i].shimmer_rate_hz);
            self.osc_shimmer_phase[i] = matched_old
                .map(|j| old_osc_shimmer_phase[j])
                .unwrap_or(wrap_phase(str_modes[i].shimmer_phase));
        }
        for i in no..old_n {
            self.osc_f0[i] = 0.0;
            self.osc_inc[i] = 0;
            self.osc_amp[i] = 0.0;
            self.osc_shimmer_depth[i] = 0.0;
            self.osc_shimmer_rate[i] = 0.0;
        }
    }

    /// Update vibrato depth/attack for already-running voices without rebuilding modal modes.
    pub fn set_live_vibrato(&mut self, amount: f32, attack_ms: f32) {
        self.vib_amt = fclamp(amount, 0.0, 0.03);
        self.vib_att = fmax(1.0, attack_ms * self.sr / 1000.0);
    }

    /// Note-off: bump string decay rates + release the bow/noise envelopes.
    pub fn release(&mut self) {
        if self.releasing {
            return;
        }
        self.gate = false;
        self.releasing = true;
        self.str_bank.bump(self.note_off_decay);
        self.bow_env.release();
        self.nz_env.release();
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// True once the voice has been released (note-off). Used by the engine's voice-stealing.
    pub fn is_releasing(&self) -> bool {
        self.releasing
    }

    /// Feed the host audio sample for the next `tick` — used only by the mic exciter (type 2),
    /// reproducing 2032's `p Mic`: `adc~ -> *~ mic -> resonators~`. No-op for impact/bow voices.
    pub fn set_input(&mut self, sample: f32) {
        self.ext_in = sample;
    }

    #[inline]
    fn noise(&mut self) -> f32 {
        // xorshift32 -> [-1, 1]
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Produce one (dry string) sample. `lfo` is the engine's shared vibrato LFO value.
    pub fn tick(&mut self, lfo: f32, sine: &[f32]) -> f32 {
        if !self.active {
            return 0.0;
        }
        // p Vibrato: retune string + oscbank at control rate (every 64 samples)
        if self.vib_amt != 0.0 && (self.cnt & 63) == 0 {
            let t = self.vib_t as f32;
            let env_a = if t < self.vib_att {
                t / self.vib_att
            } else {
                1.0
            };
            let mult = 1.0 + self.vib_amt * env_a * lfo;
            self.str_bank.retune(mult);
            for i in 0..self.n_osc {
                self.osc_inc[i] = (self.osc_f0[i] * mult / self.sr * 4_294_967_296.0) as u32;
            }
        }
        // Saturate rather than wrap: a u32 wrap after ~24.85 h of one held
        // voice would re-trigger the vibrato attack ramp; saturation pins the
        // envelope at its fully-attacked state instead (bit-identical until
        // the would-be wrap instant).
        self.vib_t = self.vib_t.saturating_add(1);

        let x = if self.exciter == 1 {
            // oscbank~: 32-bit fixed-point phase, truncated (non-interpolating) table read
            let shift = 32 - sine.len().trailing_zeros();
            let mut osc = 0.0;
            for i in 0..self.n_osc {
                let idx = (self.osc_ph[i] >> shift) as usize;
                let mut amp = self.osc_amp[i];
                if self.osc_shimmer_depth[i] > 1.0e-6 && self.osc_shimmer_rate[i] > 0.0 {
                    amp *= fmax(
                        0.0,
                        1.0 + self.osc_shimmer_depth[i] * xm::sin(self.osc_shimmer_phase[i]),
                    );
                    self.osc_shimmer_phase[i] = wrap_phase(
                        self.osc_shimmer_phase[i] + TAU * self.osc_shimmer_rate[i] / self.sr,
                    );
                }
                osc += amp * sine[idx];
                self.osc_ph[i] = self.osc_ph[i].wrapping_add(self.osc_inc[i]);
            }
            // pink (Paul Kellet) -> reson~
            let wn = self.noise();
            self.pb[0] = 0.99886 * self.pb[0] + wn * 0.0555179;
            self.pb[1] = 0.99332 * self.pb[1] + wn * 0.0750759;
            self.pb[2] = 0.96900 * self.pb[2] + wn * 0.1538520;
            self.pb[3] = 0.86650 * self.pb[3] + wn * 0.3104856;
            self.pb[4] = 0.55000 * self.pb[4] + wn * 0.5329522;
            self.pb[5] = -0.7616 * self.pb[5] - wn * 0.0168980;
            let nz = (self.pb[0]
                + self.pb[1]
                + self.pb[2]
                + self.pb[3]
                + self.pb[4]
                + self.pb[5]
                + self.pb[6]
                + wn * 0.5362)
                * 0.11;
            self.pb[6] = wn * 0.115926;
            let bp = self.rs_a0 * (nz - self.rs_r2 * self.rs_x2) + self.rs_b1 * self.rs_y1
                - self.rs_r2 * self.rs_y2;
            self.rs_x2 = self.rs_x1;
            self.rs_x1 = nz;
            self.rs_y2 = self.rs_y1;
            self.rs_y1 = bp;
            let be = self.vd * self.bow_env.tick();
            let ne = self.vd * self.nz_env.tick();
            let bow_mix = xm::sqrt(1.0 - self.cont_fade);
            let noise_mix = xm::sqrt(self.cont_fade);
            osc * bow_mix * be + bp * noise_mix * ne * CONTINUOUS_NOISE_GAIN
        } else if self.exciter == 2 {
            // p Mic: 2032 routes `adc~ -> *~ mic -> resonators~`. The host feeds live audio via
            // `set_input` (the engine's `render_with_input` supplies it per sample); it drives the
            // per-note string bank. With no host input (e.g. the keyboard prototype) ext_in stays
            // 0 → silent — but the path is real, not a fake impact/bow.
            self.ext_in * self.mic
        } else if self.cnt < self.click_len {
            self.click_amp * (1.0 - xm::cos(2.0 * TAU * self.cnt as f32 / self.click_len as f32))
        } else {
            0.0
        };
        self.cnt = self.cnt.wrapping_add(1);

        let out = self.str_bank.tick(x);
        let dead = if self.exciter == 1 {
            self.releasing && self.bow_env.state == 5 && self.nz_env.state == 5
        } else {
            false
        };
        if (fabs(out) < 2.0e-5 && (self.exciter != 1 || !self.gate)) || dead {
            self.idle += 1;
        } else {
            self.idle = 0;
        }
        if self.idle > 4000 {
            self.active = false;
        }
        out
    }
}

impl Default for ModalVoice {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice controls these tests start from; each test states any it
    /// changes.
    fn voice_params() -> VoiceParams {
        VoiceParams {
            exciter: 0,
            impact_hardness: 50.0,
            cont_fade: 0.0,
            noise_cf: 200.0,
            noise_q: 1.0,
            mic: 1.0,
            bow_adsr: [15.0, 100.0, 141.40001, 500.0],
            noise_adsr: [15.0, 100.0, 141.40001, 500.0],
            note_off_decay: 10.0,
            vib_amount: 0.0,
            vib_attack_ms: 0.0,
        }
    }

    const SR: f32 = 48_000.0;

    fn rms(buf: &[f32]) -> f32 {
        let sumsq: f32 = buf.iter().map(|s| s * s).sum();
        (sumsq / buf.len() as f32).sqrt()
    }

    // --- modal ---

    fn str_modes() -> [ResonatorMode; 3] {
        [
            ResonatorMode {
                freq_hz: 220.0,
                gain: 1.0,
                rate_hz: 1.0,
                osc_amp: 2.0,
                ..ResonatorMode::silent()
            },
            ResonatorMode {
                freq_hz: 440.0,
                gain: 0.5,
                rate_hz: 2.0,
                osc_amp: 1.0,
                ..ResonatorMode::silent()
            },
            ResonatorMode {
                freq_hz: 660.0,
                gain: 0.33,
                rate_hz: 4.0,
                osc_amp: 2.0 / 3.0,
                ..ResonatorMode::silent()
            },
        ]
    }

    fn sine_tab() -> Vec<f32> {
        (0..4096).map(|i| (TAU * i as f32 / 4096.0).sin()).collect()
    }

    #[test]
    fn impact_voice_rings_then_releases() {
        let mut v = ModalVoice::new();
        let p = voice_params();
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        let mut e = 0.0f32;
        for _ in 0..(0.2 * SR) as usize {
            let s = v.tick(0.0, &tab);
            e += s * s;
        }
        assert!(e > 0.0, "impact voice should ring");
        v.release();
        for _ in 0..(2.0 * SR) as usize {
            v.tick(0.0, &tab);
        }
        assert!(!v.is_active(), "voice must free after release");
    }

    #[test]
    fn continuous_voice_sustains_under_gate() {
        let mut v = ModalVoice::new();
        let mut p = voice_params();
        p.exciter = 1;
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        let mut buf = [0.0f32; 4096];
        for s in buf.iter_mut() {
            *s = v.tick(0.0, &tab);
        }
        assert!(rms(&buf) > 0.0, "bow voice should sustain");
        assert!(buf.iter().all(|s| fabs(*s) < 50.0), "should not blow up");
    }

    #[test]
    fn continuous_fade_keeps_branch_loudness_balanced() {
        fn profile(fade: f32) -> f32 {
            let mut v = ModalVoice::new();
            let p = VoiceParams {
                exciter: 1,
                cont_fade: fade,
                bow_adsr: [1.0, 1.0, 200.0, 1.0],
                noise_adsr: [1.0, 1.0, 200.0, 1.0],
                ..voice_params()
            };
            v.start(&str_modes(), &p, SR, 0.9);
            let tab = sine_tab();
            for _ in 0..4096 {
                v.tick(0.0, &tab);
            }
            let mut buf = [0.0f32; 16_384];
            for sample in buf.iter_mut() {
                *sample = v.tick(0.0, &tab);
            }
            rms(&buf)
        }

        let r0 = profile(0.0);
        let r50 = profile(50.0);
        let r100 = profile(100.0);
        let min = r0.min(r50).min(r100);
        let max = r0.max(r50).max(r100);
        assert!(
            max / min < 2.0,
            "continuous fade should not jump by orders of magnitude: 0={r0}, 50={r50}, 100={r100}"
        );
    }

    #[test]
    fn bank_is_bounded_under_resonant_drive() {
        // Sustained on-resonance drive must stay bounded (CNMAT a1 = g·sinω·(1-r)).
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(&str_modes(), SR);
        let w = TAU * 220.0 / SR;
        let mut ph = 0.0f32;
        let mut peak = 0.0f32;
        for _ in 0..(SR as usize) {
            let drive = ph.sin();
            ph += w;
            if ph >= TAU {
                ph -= TAU;
            }
            let y = fabs(b.tick(drive));
            if y > peak {
                peak = y;
            }
        }
        assert!(
            peak < 5.0,
            "resonant-norm bank must not run away, peak {peak}"
        );
    }

    #[test]
    fn adsr_sustain_uses_2032_scaling() {
        // 2032 `p format`: sustain_slider × 0.005 (100 → 0.5).
        assert!((adsr_resolve([10.0, 20.0, 100.0, 30.0])[2] - 0.5).abs() < 1e-6);
        assert!((adsr_resolve([10.0, 20.0, 70.0, 30.0])[2] - 0.35).abs() < 1e-6);
        // An all-zero list is four stated zeros; no number stands in for it.
        assert_eq!(adsr_resolve([0.0, 0.0, 0.0, 0.0]), [0.0, 0.0, 0.0, 0.0]);
        // The numbers a sound now states where it once left the envelope out
        // reach the engine as exactly the numbers the removed fallback gave
        // (15 ms, 100 ms, sustain 0.707, 500 ms), bit for bit.
        assert_eq!(adsr_resolve([15.0, 100.0, 141.40001, 500.0]), [15.0, 100.0, 0.707, 500.0]);
        assert_eq!(adsr_resolve([10.0, 20.0, 100.0, 30.0])[0], 10.0); // attack passes through
    }

    #[test]
    fn note_off_rescales_gain_like_2032() {
        // 2032 re-sends gain = gains/(rate+NoteOffDecay) on note-off. With g = gains/rate stored,
        // bump(add) must scale g by rate/(rate+add) so g·(rate+add) (= StringGains) stays invariant.
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(
            &[ResonatorMode {
                freq_hz: 300.0,
                gain: 0.5,
                rate_hz: 2.0,
                osc_amp: 1.0,
                ..ResonatorMode::silent()
            }],
            SR,
        ); // StringGains = g·rate = 1.0
        let sg = b.g[0] * b.base_rate[0];
        b.bump(8.0); // note-off adds 8 -> effective rate 10
        let after = b.g[0] * (b.base_rate[0] + 8.0);
        assert!(
            (after - sg).abs() < 1e-6,
            "g·rate must stay = StringGains ({sg}), got {after}"
        );
    }

    #[test]
    fn arousal_activity_metadata_modulates_coefficients_without_zero_default_drift() {
        let mut static_bank: Bank<MAX_STR> = Bank::new();
        static_bank.load(&str_modes(), SR);
        let static_b0 = static_bank.b0[0];
        let static_a1 = static_bank.a1[0];
        for _ in 0..32 {
            static_bank.tick(1.0);
        }
        assert_eq!(static_bank.b0[0].to_bits(), static_b0.to_bits());
        assert_eq!(static_bank.a1[0].to_bits(), static_a1.to_bits());

        let mut active = str_modes();
        active[0].shimmer_depth = 0.25;
        active[0].shimmer_rate_hz = 4.0;
        active[0].shimmer_phase = PI * 0.5;
        active[1].jitter_depth = 0.01;
        active[1].jitter_rate_hz = 5.0;
        active[1].jitter_phase = PI * 0.5;
        let mut active_bank: Bank<MAX_STR> = Bank::new();
        active_bank.load(&active, SR);
        let shimmer_b0 = active_bank.b0[0];
        let jitter_a1 = active_bank.a1[1];
        active_bank.tick(1.0);
        assert_ne!(active_bank.b0[0].to_bits(), shimmer_b0.to_bits());
        assert_ne!(active_bank.a1[1].to_bits(), jitter_a1.to_bits());
        assert!(active_bank.w0[1] * (1.0 + active_bank.jitter_depth[1]) < PI);
    }

    #[test]
    fn arousal_activity_metadata_modulates_continuous_oscillator() {
        let mut static_voice = ModalVoice::new();
        let mut active_voice = ModalVoice::new();
        let p = VoiceParams {
            exciter: 1,
            cont_fade: 0.0,
            bow_adsr: [1.0, 1.0, 200.0, 1.0],
            noise_adsr: [1.0, 1.0, 0.0, 1.0],
            ..voice_params()
        };
        static_voice.start(&str_modes(), &p, SR, 0.9);
        let mut active_modes = str_modes();
        active_modes[0].shimmer_depth = 0.45;
        active_modes[0].shimmer_rate_hz = 4.1;
        active_modes[0].shimmer_phase = PI * 0.5;
        active_modes[1].jitter_depth = 0.03;
        active_modes[1].jitter_rate_hz = 6.7;
        active_modes[1].jitter_phase = PI * 0.5;
        active_voice.start(&active_modes, &p, SR, 0.9);
        let tab = sine_tab();
        let mut static_buf = [0.0f32; 8192];
        let mut active_buf = [0.0f32; 8192];
        for sample in static_buf.iter_mut() {
            *sample = static_voice.tick(0.0, &tab);
        }
        for sample in active_buf.iter_mut() {
            *sample = active_voice.tick(0.0, &tab);
        }
        let base = rms(&static_buf);
        let diff = static_buf
            .iter()
            .zip(active_buf.iter())
            .map(|(a, b)| {
                let d = a - b;
                d * d
            })
            .sum::<f32>()
            / static_buf.len() as f32;
        let diff = diff.sqrt();

        assert!(base > 1.0e-6, "continuous base voice should be audible");
        assert!(
            diff / base > 0.01,
            "continuous AP2 modulation should be material, base {base}, diff {diff}"
        );
    }

    #[test]
    fn max_modes_bank_matches_max_str_bank_for_original_capacity() {
        let modes = str_modes();
        let mut original: Bank<MAX_STR> = Bank::new();
        let mut expanded: Bank<MAX_MODES> = Bank::new();
        original.load(&modes, SR);
        expanded.load(&modes, SR);
        for i in 0..512 {
            let drive = if i == 0 { 1.0 } else { 0.0 };
            assert_eq!(
                original.tick(drive).to_bits(),
                expanded.tick(drive).to_bits()
            );
        }
    }

    #[test]
    fn bank_update_modes_preserves_existing_delay_state() {
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(&str_modes(), SR);
        for _ in 0..128 {
            b.tick(1.0);
        }
        let before_y1 = b.y1[0];
        let before_y2 = b.y2[0];
        let mut next = str_modes();
        next[0].freq_hz = 330.0;
        next[0].gain = 0.75;
        next[0].rate_hz = 3.0;

        b.update_modes_preserve_state(&next, SR);

        assert_eq!(b.n, next.len());
        assert!((b.y1[0] - before_y1 * 0.75 * 0.75).abs() < before_y1.abs().max(1.0) * 1.0e-6);
        assert!((b.y2[0] - before_y2 * 0.75 * 0.75).abs() < before_y2.abs().max(1.0) * 1.0e-6);
        assert!((b.w0[0] - TAU * 330.0 / SR).abs() < 1.0e-6);
        assert!((b.g[0] - 0.75).abs() < 1.0e-6);
        assert!((b.base_rate[0] - 3.0).abs() < 1.0e-6);
    }

    #[test]
    fn bank_live_gain_drop_scales_preserved_state_continuously() {
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(&str_modes(), SR);
        for _ in 0..256 {
            b.tick(1.0);
        }
        let before_y1 = b.y1[0];
        let before_y2 = b.y2[0];
        let mut next = str_modes();
        next[0].gain = 0.25;

        b.update_modes_preserve_state(&next, SR);

        assert!((b.y1[0] - before_y1 * 0.25 * 0.25).abs() < before_y1.abs().max(1.0) * 1.0e-6);
        assert!((b.y2[0] - before_y2 * 0.25 * 0.25).abs() < before_y2.abs().max(1.0) * 1.0e-6);
    }

    #[test]
    fn bank_live_drive_amp_drop_scales_preserved_state_continuously() {
        let mut initial = str_modes();
        initial[0].osc_amp = 8.0;
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(&initial, SR);
        for _ in 0..256 {
            b.tick(1.0);
        }
        let before_y1 = b.y1[0];
        let before_y2 = b.y2[0];
        let mut next = initial;
        next[0].osc_amp = 0.125;

        b.update_modes_preserve_state(&next, SR);

        let ratio = 0.125 / 8.0;
        let scale = ratio * ratio;
        assert!((b.y1[0] - before_y1 * scale).abs() < before_y1.abs().max(1.0) * 1.0e-6);
        assert!((b.y2[0] - before_y2 * scale).abs() < before_y2.abs().max(1.0) * 1.0e-6);
    }

    #[test]
    fn bank_topology_expansion_preserves_host_state_by_frequency() {
        let mut b: Bank<MAX_MODES> = Bank::new();
        b.load(&str_modes(), SR);
        for _ in 0..128 {
            b.tick(1.0);
        }
        let host_y1 = b.y1[0];
        let host_y2 = b.y2[0];
        let expanded = [
            ResonatorMode {
                freq_hz: 214.0,
                gain: 0.1,
                rate_hz: 1.0,
                osc_amp: 0.2,
                ..ResonatorMode::silent()
            },
            str_modes()[0],
            ResonatorMode {
                freq_hz: 226.0,
                gain: 0.1,
                rate_hz: 1.0,
                osc_amp: 0.2,
                ..ResonatorMode::silent()
            },
            str_modes()[1],
            str_modes()[2],
        ];

        b.update_modes_preserve_state(&expanded, SR);

        assert_eq!(b.y1[0], 0.0);
        assert_eq!(b.y2[0], 0.0);
        assert_eq!(b.y1[1], host_y1);
        assert_eq!(b.y2[1], host_y2);
    }

    #[test]
    fn bank_topology_contraction_discards_flankers_not_hosts() {
        let expanded = [
            ResonatorMode {
                freq_hz: 214.0,
                gain: 0.1,
                rate_hz: 1.0,
                osc_amp: 0.2,
                ..ResonatorMode::silent()
            },
            str_modes()[0],
            ResonatorMode {
                freq_hz: 226.0,
                gain: 0.1,
                rate_hz: 1.0,
                osc_amp: 0.2,
                ..ResonatorMode::silent()
            },
            str_modes()[1],
            str_modes()[2],
        ];
        let mut b: Bank<MAX_MODES> = Bank::new();
        b.load(&expanded, SR);
        for _ in 0..128 {
            b.tick(1.0);
        }
        let host_y1 = b.y1[1];
        let host_y2 = b.y2[1];

        b.update_modes_preserve_state(&str_modes(), SR);

        assert_eq!(b.y1[0], host_y1);
        assert_eq!(b.y2[0], host_y2);
    }

    /// A struck bank whose live retune also changes the mode count (partials
    /// crossing the Nyquist cap during a bend) keeps its ringing energy: a
    /// retune whose frequencies match no old mode exactly must not zero every
    /// mode and silence the voice mid-bend.
    #[test]
    fn bank_retune_that_changes_mode_count_keeps_ringing_energy() {
        fn series(f0: f32, count: usize) -> [ResonatorMode; 8] {
            let mut out = [ResonatorMode::silent(); 8];
            for (k, m) in out.iter_mut().enumerate().take(count) {
                *m = ResonatorMode {
                    freq_hz: f0 * (k as f32 + 1.0),
                    gain: 0.5,
                    rate_hz: 2.0,
                    ..ResonatorMode::silent()
                };
            }
            out
        }
        let mut b: Bank<MAX_STR> = Bank::new();
        b.load(&series(300.0, 8), SR);
        for _ in 0..128 {
            b.tick(1.0); // strike
        }
        for _ in 0..2_000 {
            b.tick(0.0);
        }
        let mut energy_before = 0.0f32;
        for i in 0..8 {
            energy_before += b.y1[i] * b.y1[i] + b.y2[i] * b.y2[i];
        }
        assert!(
            energy_before > 0.0,
            "bank must be ringing before the retune"
        );

        // Bend up by 4 cents and lose the top partial (7 modes left).
        let up = 300.0 * 1.002_313_3;
        b.update_modes_preserve_state(&series(up, 7)[..7], SR);
        let mut energy_after = 0.0f32;
        for i in 0..7 {
            energy_after += b.y1[i] * b.y1[i] + b.y2[i] * b.y2[i];
        }
        assert!(
            energy_after > 0.5 * energy_before,
            "retune across a count change must carry the ringing state (before {energy_before}, after {energy_after})"
        );
        assert!(
            (b.w0[0] - TAU * up / SR).abs() < 1.0e-6,
            "fundamental retuned"
        );
        let mut rms = 0.0f32;
        for _ in 0..480 {
            let y = b.tick(0.0);
            rms += y * y;
        }
        assert!(rms > 0.0, "the bank keeps sounding after the retune");

        // And back down past the cap the other way (8 modes again).
        b.update_modes_preserve_state(&series(300.0, 8), SR);
        let mut energy_back = 0.0f32;
        for i in 0..8 {
            energy_back += b.y1[i] * b.y1[i] + b.y2[i] * b.y2[i];
        }
        assert!(energy_back > 0.0, "state survives the return bend too");
    }

    #[test]
    fn modal_voice_update_modes_keeps_voice_active() {
        let mut v = ModalVoice::new();
        let p = voice_params();
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        for _ in 0..256 {
            v.tick(0.0, &tab);
        }

        let mut next = str_modes();
        next[1].freq_hz = 510.0;
        v.update_modes(&next, &p, SR);

        assert!(v.is_active());
        assert!(!v.is_releasing());
        assert!((v.osc_f0[1] - 510.0).abs() < 1.0e-6);
    }

    #[test]
    fn continuous_oscillator_amplitude_follows_mode_metadata_not_sorted_index() {
        let mut v = ModalVoice::new();
        let p = VoiceParams {
            exciter: 1,
            ..voice_params()
        };
        let high = ResonatorMode {
            freq_hz: 880.0,
            gain: 0.25,
            rate_hz: 4.0,
            osc_amp: 0.5,
            ..ResonatorMode::silent()
        };
        v.start(&[high], &p, SR, 0.9);
        let original_amp = v.osc_amp[0];

        let low_flanker = ResonatorMode {
            freq_hz: 110.0,
            gain: 0.5,
            rate_hz: 1.0,
            osc_amp: 0.8,
            ..ResonatorMode::silent()
        };
        v.start(&[low_flanker, high], &p, SR, 0.9);
        assert!((v.osc_amp[1] - original_amp).abs() < 1.0e-6);
    }

    #[test]
    fn continuous_oscillator_zero_metadata_stays_silent() {
        let mut v = ModalVoice::new();
        let p = VoiceParams {
            exciter: 1,
            ..voice_params()
        };
        v.start(
            &[ResonatorMode {
                freq_hz: 880.0,
                gain: 0.25,
                rate_hz: 4.0,
                osc_amp: 0.0,
                ..ResonatorMode::silent()
            }],
            &p,
            SR,
            0.9,
        );

        assert_eq!(v.osc_amp[0], 0.0);
    }

    #[test]
    fn continuous_oscillator_phase_tracks_host_across_topology_expansion() {
        let mut v = ModalVoice::new();
        let p = VoiceParams {
            exciter: 1,
            ..voice_params()
        };
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        for _ in 0..64 {
            v.tick(0.0, &tab);
        }
        let host_phase = v.osc_ph[0];
        let expanded = [
            ResonatorMode {
                freq_hz: 214.0,
                gain: 0.1,
                rate_hz: 1.0,
                osc_amp: 0.2,
                ..ResonatorMode::silent()
            },
            str_modes()[0],
            str_modes()[1],
            str_modes()[2],
        ];

        v.update_modes(&expanded, &p, SR);

        assert_eq!(v.osc_ph[0], 0);
        assert_eq!(v.osc_ph[1], host_phase);
    }

    #[test]
    fn vibrato_attack_counter_saturates_instead_of_wrapping() {
        // A wrap at u32::MAX (about 24.85 hours of one held voice at 48 kHz)
        // would restart the attack ramp - an audible spurious vibrato dip.
        let mut v = ModalVoice::new();
        let p = voice_params();
        v.start(&str_modes(), &p, SR, 0.9);
        v.vib_t = u32::MAX;
        let tab = sine_tab();
        v.tick(0.0, &tab);
        assert_eq!(
            v.vib_t,
            u32::MAX,
            "the vibrato attack counter must saturate, not wrap"
        );
    }

    #[test]
    fn vibrato_zero_live_update_restores_unity_multiplier() {
        let mut v = ModalVoice::new();
        let mut p = VoiceParams {
            exciter: 1,
            vib_amount: 0.03,
            vib_attack_ms: 0.0,
            ..voice_params()
        };
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();

        for _ in 0..65 {
            v.tick(1.0, &tab);
        }
        assert!(
            v.str_bank.mult > 1.0,
            "precondition: vibrato should have detuned the bank"
        );

        p.vib_amount = 0.0;
        v.update_modes(&str_modes(), &p, SR);
        for _ in 0..128 {
            v.tick(0.0, &tab);
        }

        assert!(
            (v.str_bank.mult - 1.0).abs() < 1.0e-6,
            "vibrato amount 0 must restore bank multiplier to unity, got {}",
            v.str_bank.mult
        );
    }

    #[test]
    fn mic_exciter_passes_host_input_through_resonators() {
        // exciter 2 with host audio fed via set_input drives the per-note string resonators
        // (2032 p Mic: adc~ -> *~ mic -> resonators~). A short input burst must make it ring.
        let mut v = ModalVoice::new();
        let mut p = voice_params();
        p.exciter = 2;
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        let mut e = 0.0f32;
        for n in 0..4096 {
            v.set_input(if n < 64 { 1.0 } else { 0.0 });
            let s = v.tick(0.0, &tab);
            e += s * s;
        }
        assert!(
            e > 0.0,
            "mic mode must pass host input through the string resonators"
        );
    }

    #[test]
    fn mic_exciter_is_silent_not_impact() {
        // exciter 2 (mic) has no live-input path in the portable core → no internal excitation,
        // so it must be silent rather than firing the impact click (exciter 0).
        let mut v = ModalVoice::new();
        let mut p = voice_params();
        p.exciter = 2;
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        let mut e = 0.0f32;
        for _ in 0..512 {
            let s = v.tick(0.0, &tab);
            e += s * s;
        }
        assert!(e < 1e-9, "mic mode must be silent, got energy {e}");
    }

    #[test]
    fn noise_resonator_stays_bounded_under_low_q_retarget() {
        // noise_q below the live setter's [1, 25] clamp is reachable via a
        // directly-loaded .melosound: validate_melo_sound never bounds
        // exciter.continuous.q. The approx exp(x) = 1 + x then puts the pole
        // outside the unit circle unless the radius is clamped like set_rate's.
        let mut v = ModalVoice::new();
        let p = VoiceParams {
            exciter: 1, // continuous/bow - exercises the noise-resonator branch
            noise_cf: 2000.0,
            noise_q: 0.05,
            ..voice_params()
        };
        v.start(&str_modes(), &p, SR, 0.9);
        let tab = sine_tab();
        for i in 0..2000 {
            let s = v.tick(0.0, &tab);
            assert!(
                s.is_finite(),
                "noise resonator diverged to non-finite at sample {i}: {s}"
            );
            assert!(fabs(s) < 50.0, "noise resonator blew up at sample {i}: {s}");
        }
    }
}
