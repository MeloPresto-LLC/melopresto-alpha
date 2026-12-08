//! `dt-sound` — the format-blind modal render core for Dynamic Tonality.
//!
//! Holds the live single-instrument voice bank, the GLOBAL body-resonance bank,
//! and the STEREO reverb, and renders summed polyphony to a stereo buffer. It
//! sees only Hz modes ([`ResonatorMode`]) and DSP scalars — never a `MeloSound`,
//! a temperament, a body model, or a note name. This is the Hz-only Dynamic
//! Tonality seam carried one level up from [`dt_synth`]: the host
//! (`melo-sound`) owns the catalog/format and the lattice → cents → Hz
//! chain, and feeds this core already-placed modes plus a per-block
//! [`GlobalRender`] of mix scalars. NAM-005-clean by construction.
//!
//! The voice graph mirrors the 2032 `ModalEngine`: per-note string voices
//! summed (`*~ 0.5`), then `p Body` (dry/wet body crossfade) and a `freeverb~`
//! stereo tail, scaled by Volume with a `dac~` hard-clip.

#![forbid(unsafe_code)]

use dt_synth::{Bank, ModalVoice, ResonatorMode, VoiceParams, MAX_BODY, MAX_MODES, MAX_VOICES};
use std::f32::consts::TAU;

/// How long a displaced voice takes to fade out, in milliseconds
/// (`Specs/MeloPresto_Jammer_Spec.md` section 4.6).
pub const STOLEN_VOICE_FADE_MS: f32 = 5.0;

// --- freeverb (Schröder–Moorer; the `freeverb~` external 2032 ships) --------

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    lpf: f32,
}
impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            lpf: 0.0,
        }
    }
    #[inline]
    fn tick(&mut self, inp: f32, feedback: f32, damp: f32) -> f32 {
        let y = self.buf[self.idx];
        self.lpf = y * (1.0 - damp) + self.lpf * damp;
        self.buf[self.idx] = inp + self.lpf * feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }
}
struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}
impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let bv = self.buf[self.idx];
        let y = bv - x;
        self.buf[self.idx] = x + bv * 0.5;
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }
}

/// 2032's `freeverb~`: 8 damped combs + 4 allpass per channel, right bank offset by
/// stereospread=23, width=1 (no L/R cross-mix). gain (fixedgain)=0.015.
///
/// Verified against the canonical Schröder–Moorer Freeverb that `freeverb~.mxo` ports: comb
/// tunings 1116/1188/1277/1356/1422/1491/1557/1617, allpass 556/441/341/225 (@44.1k, scaled by
/// sr), allpass feedback 0.5. Control mapping per the private source trace:
/// `feedback = 0.7 + 0.28·room`, `damp = damping·0.4`, and (in [`ModalCore::render`]) a dry/wet
/// crossfade. The raw return is normalized so the exposed mix control is plainly audible instead of
/// blending a much quieter Freeverb return against the dry body signal. The only piece not
/// independently verifiable is the compiled external's bit-exact internals; the constants and
/// mapping above are the standard ones.
const FREEVERB_INPUT_GAIN: f32 = 0.015;
const FREEVERB_WET_RETURN_GAIN: f32 = 2.5;

struct Freeverb {
    comb_l: Vec<Comb>,
    comb_r: Vec<Comb>,
    ap_l: Vec<Allpass>,
    ap_r: Vec<Allpass>,
    feedback: f32,
    damp: f32,
}
impl Freeverb {
    fn new(sr: f32) -> Self {
        let scale = sr / 44_100.0;
        let spread = 23usize;
        let ctun = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        let atun = [556, 441, 341, 225];
        let cl = |n: i32| ((n as f32) * scale).round() as usize;
        Self {
            comb_l: ctun.iter().map(|&n| Comb::new(cl(n))).collect(),
            comb_r: ctun.iter().map(|&n| Comb::new(cl(n) + spread)).collect(),
            ap_l: atun.iter().map(|&n| Allpass::new(cl(n))).collect(),
            ap_r: atun.iter().map(|&n| Allpass::new(cl(n) + spread)).collect(),
            feedback: 0.84,
            damp: 0.2,
        }
    }
    /// Zero every delay line (no allocation): the hard-reset / panic path.
    fn clear(&mut self) {
        for c in self.comb_l.iter_mut().chain(self.comb_r.iter_mut()) {
            c.buf.iter_mut().for_each(|v| *v = 0.0);
            c.idx = 0;
            c.lpf = 0.0;
        }
        for a in self.ap_l.iter_mut().chain(self.ap_r.iter_mut()) {
            a.buf.iter_mut().for_each(|v| *v = 0.0);
            a.idx = 0;
        }
    }

    fn set_room(&mut self, r: f32) {
        self.feedback = 0.7 + 0.28 * r.clamp(0.0, 1.0);
    }
    fn set_damp(&mut self, d: f32) {
        self.damp = d.clamp(0.0, 1.0) * 0.4;
    }
    fn process(&mut self, x: f32) -> (f32, f32) {
        let inp = x * FREEVERB_INPUT_GAIN;
        let mut l = 0.0;
        for c in self.comb_l.iter_mut() {
            l += c.tick(inp, self.feedback, self.damp);
        }
        for a in self.ap_l.iter_mut() {
            l = a.tick(l);
        }
        let mut r = 0.0;
        for c in self.comb_r.iter_mut() {
            r += c.tick(inp, self.feedback, self.damp);
        }
        for a in self.ap_r.iter_mut() {
            r = a.tick(r);
        }
        (l * FREEVERB_WET_RETURN_GAIN, r * FREEVERB_WET_RETURN_GAIN)
    }
}

/// 2032 has no limiter; its `dac~` output hard-clips at ±1. Bit-linear below 1.
#[inline]
fn clip(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else if x < -1.0 {
        -1.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

// --- the format-blind render core ------------------------------------------

struct CoreVoice {
    /// Opaque, host-assigned voice identity (used only for note-off / retune
    /// matching). The core never interprets it.
    id: u64,
    f0_hz: f32,
    voice: ModalVoice,
}

/// A voice that gave way to a new one and is fading to silence. A fading voice
/// has no identity: the host cannot release, retune or count it.
struct FadingVoice {
    voice: ModalVoice,
    /// Samples of the fade still to render.
    remaining: u32,
    /// Length of the whole fade in samples.
    total: u32,
}

/// Per-block global render controls, projected from the live instrument by the
/// host. All scalars — no format types — so the core stays format-blind. The
/// `body_direct`/`body_wet` pair is the already-computed `p Body` crossfade; the
/// host derives it from its own body-xfade mapping.
#[derive(Debug, Clone, Copy)]
pub struct GlobalRender {
    pub volume: f32,
    pub reverb_mix: f32,
    pub body_direct: f32,
    pub body_wet: f32,
    pub vib_speed_hz: f32,
    pub tremolo_depth: f32,
    pub tremolo_speed_hz: f32,
    pub room_size: f32,
    pub damping: f32,
}

/// How [`ModalCore::start_voice`] found room for a new voice. The host keeps
/// its own per-voice metadata keyed by the opaque id, so it needs to know
/// which id (if any) was stolen to make room (RT-001: a deterministic,
/// reportable steal disposition rather than a silent drop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceStart {
    /// A free slot was available.
    Started,
    /// The bank was full; the first already-releasing voice (by allocation
    /// order) with this id was discarded.
    StoleReleasing(u64),
    /// The bank was full with no releasing voice; the oldest voice with this
    /// id was discarded.
    StoleOldest(u64),
}

/// Polyphonic modal render core: per-note string voices summed, then a GLOBAL
/// body bank, a STEREO `freeverb~`, and dry/wet scaled by Volume. Mono-timbral
/// (one live instrument); multi-timbral hosts mix several cores externally.
///
/// Storage is preallocated once in [`ModalCore::new`] (voice bank capacity
/// `MAX_VOICES`, retune scratch `MAX_MODES`): starting, releasing, retuning,
/// and rendering voices never allocate afterwards (RT-001, RT-003).
pub struct ModalCore {
    sr: f32,
    master: f32,
    voices: Vec<CoreVoice>,
    /// Displaced voices fading out over [`STOLEN_VOICE_FADE_MS`].
    fading: Vec<FadingVoice>,
    body_bank: Bank<MAX_BODY>,
    reverb: Freeverb,
    vib_phase: f32,
    tremolo_phase: f32,
    sine: Vec<f32>, // oscbank~ 4096-pt sine table (one cycle), shared by all voices
    /// Preallocated mode buffer handed to the host's retune closure so a
    /// live retune never allocates.
    mode_scratch: Vec<ResonatorMode>,
}

impl ModalCore {
    /// A fresh core at sample rate `sr`, master 1.0, no voices, empty body bank.
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            master: 1.0,
            voices: Vec::with_capacity(MAX_VOICES),
            fading: Vec::with_capacity(MAX_VOICES),
            body_bank: Bank::new(),
            reverb: Freeverb::new(sr),
            vib_phase: 0.0,
            tremolo_phase: 0.0,
            sine: (0..4096).map(|i| (TAU * i as f32 / 4096.0).sin()).collect(),
            mode_scratch: Vec::with_capacity(MAX_MODES),
        }
    }

    pub fn sr(&self) -> f32 {
        self.sr
    }
    pub fn set_master(&mut self, g: f32) {
        self.master = g;
    }

    /// Read back the f0 of the voice at `idx` in allocation order (test/inspection
    /// aid; the host tracks note→voice mapping itself).
    pub fn voice_f0(&self, idx: usize) -> Option<f32> {
        self.voices.get(idx).map(|v| v.f0_hz)
    }

    /// Change sample rate and rebuild the reverb at the new rate. The host must
    /// reload the body bank afterwards (it owns the body modes).
    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = sr;
        self.reverb = Freeverb::new(sr);
    }

    /// Replace the global body-resonance bank from already-placed Hz modes.
    pub fn load_body(&mut self, modes: &[ResonatorMode]) {
        self.body_bank.load(modes, self.sr);
    }

    /// Number of currently-allocated voices (≤ `MAX_VOICES`).
    pub fn active_voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Start a voice from already-placed Hz `modes`. Mirrors 2032 `poly~ 16`:
    /// at capacity, steal an already-releasing voice first, else the oldest.
    /// The voice that gives way fades out over [`STOLEN_VOICE_FADE_MS`]
    /// instead of cutting off. Returns which voice (by opaque id) made room,
    /// if any.
    pub fn start_voice(
        &mut self,
        id: u64,
        f0_hz: f32,
        modes: &[ResonatorMode],
        params: &VoiceParams,
        velocity: f32,
    ) -> VoiceStart {
        let mut voice = ModalVoice::new();
        voice.start(modes, params, self.sr, velocity);
        let (displaced, outcome) = self.next_displacement();
        if let Some(idx) = displaced {
            let stolen = self.voices.remove(idx);
            // The fade list is preallocated; if it is ever full, the fade
            // nearest to silence ends now, so this path never allocates.
            if self.fading.len() >= MAX_VOICES {
                self.fading.remove(0);
            }
            let total = ((STOLEN_VOICE_FADE_MS * 0.001 * self.sr).round() as u32).max(1);
            self.fading.push(FadingVoice {
                voice: stolen.voice,
                remaining: total,
                total,
            });
        }
        self.voices.push(CoreVoice { id, f0_hz, voice });
        outcome
    }

    /// What the next [`ModalCore::start_voice`] will report, without starting
    /// anything: a free slot, or which voice gives way. A host that must end a
    /// held voice explicitly before the voice is taken asks here first.
    pub fn next_voice_start(&self) -> VoiceStart {
        self.next_displacement().1
    }

    /// The one statement of the stealing rule: at capacity the first
    /// already-releasing voice gives way, else the oldest voice.
    fn next_displacement(&self) -> (Option<usize>, VoiceStart) {
        if self.voices.len() < MAX_VOICES {
            return (None, VoiceStart::Started);
        }
        match self.voices.iter().position(|ev| ev.voice.is_releasing()) {
            Some(idx) => (Some(idx), VoiceStart::StoleReleasing(self.voices[idx].id)),
            None => (Some(0), VoiceStart::StoleOldest(self.voices[0].id)),
        }
    }

    /// True while any voice (held or releasing) carries host id `id`.
    pub fn has_voice(&self, id: u64) -> bool {
        self.voices.iter().any(|ev| ev.id == id)
    }

    /// True if every voice carrying `id` is releasing (false if none exists).
    pub fn voice_is_releasing(&self, id: u64) -> bool {
        let mut seen = false;
        for ev in self.voices.iter() {
            if ev.id == id {
                if !ev.voice.is_releasing() {
                    return false;
                }
                seen = true;
            }
        }
        seen
    }

    /// The current fundamental of the first voice carrying `id`.
    pub fn voice_f0_by_id(&self, id: u64) -> Option<f32> {
        self.voices.iter().find(|ev| ev.id == id).map(|ev| ev.f0_hz)
    }

    /// Retune every held (non-releasing) voice carrying `id` in place from
    /// already-placed `modes` at the new fundamental `f0_hz`, preserving
    /// resonator state (no restrike). Returns how many voices were retuned.
    pub fn retune_voice(
        &mut self,
        id: u64,
        params: &VoiceParams,
        f0_hz: f32,
        modes: &[ResonatorMode],
    ) -> usize {
        let sr = self.sr;
        let mut n = 0;
        for ev in self.voices.iter_mut() {
            if ev.id == id && !ev.voice.is_releasing() {
                ev.f0_hz = f0_hz;
                ev.voice.update_modes(modes, params, sr);
                n += 1;
            }
        }
        n
    }

    /// Release every voice whose host id equals `id`.
    pub fn release(&mut self, id: u64) {
        for ev in self.voices.iter_mut() {
            if ev.id == id {
                ev.voice.release();
            }
        }
    }

    /// Release all voices.
    pub fn release_all(&mut self) {
        for ev in self.voices.iter_mut() {
            ev.voice.release();
        }
    }

    /// Hard-reset the whole audio state without allocating: drop every voice
    /// and zero the global body bank's and the reverb's delay lines and the
    /// modulation phases, so the next rendered sample is digital silence and
    /// a later render is independent of anything rendered before (the
    /// deactivate / panic contract).
    pub fn reset_audio_state(&mut self) {
        self.voices.clear();
        self.fading.clear();
        self.body_bank.clear_state();
        self.reverb.clear();
        self.vib_phase = 0.0;
        self.tremolo_phase = 0.0;
    }

    /// Retune held (non-releasing) voices in place without restriking them. For
    /// each held voice the host closure receives `(id, f0_hz, modes)` where
    /// `modes` is this core's preallocated, already-cleared scratch buffer; the
    /// closure fills it with the new already-placed modes and returns
    /// `Some(new_f0_hz)` to retune (the new f0 lets DTf0/host voices follow a
    /// live tuning edit) or `None` to leave the voice untouched. Releasing
    /// voices are always skipped. No allocation happens here as long as the
    /// closure stays within the scratch capacity (`MAX_MODES`).
    pub fn retune<F>(&mut self, params: &VoiceParams, mut update: F)
    where
        F: FnMut(u64, f32, &mut Vec<ResonatorMode>) -> Option<f32>,
    {
        let sr = self.sr;
        let scratch = &mut self.mode_scratch;
        for ev in self.voices.iter_mut() {
            if ev.voice.is_releasing() {
                continue;
            }
            scratch.clear();
            if let Some(f0) = update(ev.id, ev.f0_hz, scratch) {
                ev.f0_hz = f0;
                ev.voice.update_modes(scratch, params, sr);
            }
        }
    }

    /// Update vibrato depth/attack on held voices without rebuilding modal modes.
    pub fn set_live_vibrato(&mut self, amount: f32, attack_ms: f32) {
        for ev in self.voices.iter_mut() {
            if !ev.voice.is_releasing() {
                ev.voice.set_live_vibrato(amount, attack_ms);
            }
        }
    }

    /// Fill stereo `(left, right)`, feeding host audio `input` (mono, positional)
    /// to mic/exciter-2 voices; pass `&[]` for none. `g` carries the per-block
    /// global mix scalars projected from the live instrument.
    pub fn render(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32], g: &GlobalRender) {
        let dry_lvl = (1.0 - g.reverb_mix) * g.volume;
        let wet_lvl = g.reverb_mix * g.volume;
        let vib_inc = TAU * g.vib_speed_hz / self.sr;
        let tremolo_depth = g.tremolo_depth.clamp(0.0, 1.0);
        let tremolo_inc = TAU * g.tremolo_speed_hz.max(0.0) / self.sr;
        self.reverb.set_room(g.room_size);
        self.reverb.set_damp(g.damping);

        let sine: &[f32] = &self.sine; // disjoint from the fields mutated below
        let n = left.len().min(right.len());
        for k in 0..n {
            self.vib_phase += vib_inc;
            if self.vib_phase >= TAU {
                self.vib_phase -= TAU;
            }
            let lfo = self.vib_phase.sin();
            self.tremolo_phase += tremolo_inc;
            if self.tremolo_phase >= TAU {
                self.tremolo_phase -= TAU;
            }
            let tremolo_gain = if tremolo_depth == 0.0 {
                1.0
            } else {
                1.0 - tremolo_depth * (0.5 - 0.5 * self.tremolo_phase.sin())
            };
            let ext = input.get(k).copied().unwrap_or(0.0);
            let mut acc = 0.0;
            for ev in self.voices.iter_mut() {
                ev.voice.set_input(ext); // p Mic: host audio for exciter-2 voices (0 = none)
                acc += ev.voice.tick(lfo, sine);
            }
            for fading in self.fading.iter_mut().filter(|f| f.remaining > 0) {
                fading.voice.set_input(ext);
                fading.remaining -= 1;
                acc += fading.voice.tick(lfo, sine) * (fading.remaining as f32 / fading.total as f32);
            }
            let x = acc * 0.5; // *~ 0.5
            let bod = (x * g.body_direct + self.body_bank.tick(x) * g.body_wet) * tremolo_gain; // p Body + global tremolo
            let (wl, wr) = self.reverb.process(bod);
            let dl = dry_lvl * bod;
            left[k] = clip(self.master * (dl + wet_lvl * wl));
            right[k] = clip(self.master * (dl + wet_lvl * wr));
        }
        self.voices.retain(|ev| ev.voice.is_active());
        self.fading.retain(|f| f.remaining > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice controls these tests start from.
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

    #[test]
    fn reverb_is_bounded_and_decays() {
        let mut rv = Freeverb::new(48_000.0);
        rv.set_room(0.5);
        rv.set_damp(0.5);
        let (mut early, mut late) = (0.0f32, 0.0f32);
        for i in 0..96_000 {
            let x = if i < 64 { 1.0 } else { 0.0 }; // brief impulse, then silence
            let (l, r) = rv.process(x);
            let a = if l.abs() > r.abs() { l.abs() } else { r.abs() };
            if i < 24_000 {
                if a > early {
                    early = a;
                }
            } else if i > 72_000 && a > late {
                late = a;
            }
        }
        assert!(
            early.is_finite() && early < 10.0,
            "reverb must stay bounded, peak {early}"
        );
        assert!(
            late < early * 0.5,
            "reverb tail must decay (early {early}, late {late})"
        );
    }

    #[test]
    fn reverb_damping_changes_the_wet_tail() {
        let mut bright = Freeverb::new(48_000.0);
        let mut damped = Freeverb::new(48_000.0);
        bright.set_room(0.8);
        damped.set_room(0.8);
        bright.set_damp(0.0);
        damped.set_damp(1.0);

        let mut tail_abs_diff = 0.0f32;
        for i in 0..48_000 {
            let x = if i < 64 { 1.0 } else { 0.0 };
            let (bl, br) = bright.process(x);
            let (dl, dr) = damped.process(x);
            if i > 8_000 {
                tail_abs_diff += (bl - dl).abs() + (br - dr).abs();
            }
        }

        assert!(
            tail_abs_diff > 0.01,
            "changing damping should audibly change the wet tail, diff {tail_abs_diff}"
        );
    }

    #[test]
    fn clip_squashes_nan_and_keeps_infinity_clamped() {
        assert_eq!(clip(f32::NAN), 0.0);
        assert_eq!(clip(f32::INFINITY), 1.0);
        assert_eq!(clip(f32::NEG_INFINITY), -1.0);
        assert_eq!(clip(0.5), 0.5);
        assert_eq!(clip(-2.0), -1.0);
    }

    /// A core holding one ringing voice (id 0, the oldest) and silent voices
    /// in every other slot, rendered dry so the output is that one voice.
    fn full_core_with_one_ringing_voice(sr: f32) -> (ModalCore, GlobalRender) {
        let mut core = ModalCore::new(sr);
        let params = voice_params();
        let ringing = [ResonatorMode {
            freq_hz: 220.0,
            gain: 1.0,
            rate_hz: 1.0,
            ..ResonatorMode::silent()
        }];
        let silent = [ResonatorMode::silent()];
        core.start_voice(0, 220.0, &ringing, &params, 0.9);
        for id in 1..MAX_VOICES as u64 {
            core.start_voice(id, 220.0, &silent, &params, 0.9);
        }
        let g = GlobalRender {
            volume: 1.0,
            reverb_mix: 0.0,
            body_direct: 1.0,
            body_wet: 0.0,
            vib_speed_hz: 0.0,
            tremolo_depth: 0.0,
            tremolo_speed_hz: 0.0,
            room_size: 0.5,
            damping: 0.5,
        };
        (core, g)
    }

    fn render_mono(core: &mut ModalCore, g: &GlobalRender, frames: usize) -> Vec<f32> {
        let input = vec![0.0f32; frames];
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        core.render(&input, &mut left, &mut right, g);
        left
    }

    #[test]
    fn a_displaced_voice_fades_out_instead_of_cutting_off() {
        let sr = 48_000.0;
        let fade = (STOLEN_VOICE_FADE_MS * 0.001 * sr) as usize;
        let silent = [ResonatorMode::silent()];
        let params = voice_params();

        // Two identical cores; one of them has its ringing voice displaced.
        let (mut kept, g) = full_core_with_one_ringing_voice(sr);
        let (mut displaced, _) = full_core_with_one_ringing_voice(sr);
        assert_eq!(
            displaced.start_voice(99, 220.0, &silent, &params, 0.9),
            VoiceStart::StoleOldest(0)
        );
        assert_eq!(displaced.active_voice_count(), MAX_VOICES);
        assert!(!displaced.has_voice(0));

        let reference = render_mono(&mut kept, &g, fade * 2);
        let faded = render_mono(&mut displaced, &g, fade * 2);
        let energy = |samples: &[f32]| samples.iter().map(|s| s.abs()).sum::<f32>();

        // Early in the fade the displaced voice is still almost all there.
        let early = fade / 10;
        assert!(
            energy(&faded[..early]) > 0.8 * energy(&reference[..early]),
            "a displaced voice must not cut off at once"
        );
        // The fade only ever lowers the voice.
        for (faded, reference) in faded.iter().zip(&reference) {
            assert!(faded.abs() <= reference.abs() + 1.0e-6);
        }
        // After the fade the displaced voice is silent.
        assert!(energy(&reference[fade..]) > 0.0);
        assert_eq!(energy(&faded[fade..]), 0.0);
    }

    #[test]
    fn vibrato_phase_stays_wrapped_over_long_renders() {
        // Past ~175 s of continuous rendering an unwrapped f32 phase
        // accumulator loses the per-sample increment to ULP erosion; the
        // wrap (mirroring the tremolo phase) keeps it exact forever.
        let mut core = ModalCore::new(48_000.0);
        let g = GlobalRender {
            volume: 0.5,
            reverb_mix: 0.2,
            body_direct: 1.0,
            body_wet: 0.0,
            vib_speed_hz: 5.0,
            tremolo_depth: 0.0,
            tremolo_speed_hz: 0.0,
            room_size: 0.5,
            damping: 0.5,
        };
        let input = [0.0f32; 4800];
        let mut l = [0.0f32; 4800];
        let mut r = [0.0f32; 4800];
        for _ in 0..1800 {
            core.render(&input, &mut l, &mut r, &g);
        }
        assert!(
            core.vib_phase >= 0.0 && core.vib_phase < TAU,
            "vibrato phase must stay wrapped after long renders, got {}",
            core.vib_phase
        );
    }
}
