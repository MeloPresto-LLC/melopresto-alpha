// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
// Bounded sampled instrument; no application integration.
#[path = "../../src/bank.rs"] mod bank; // TEST BUILD: path
use bank::{LOOPS, NUCLEUS, PHONES, PRE, STRIDE, UNITS};
include!(concat!(env!("OUT_DIR"), "/catalogue.rs"));
fn valid_class(g: i32) -> bool {
    (MIN_NGEN..=MAX_NGEN).contains(&g)
}
/// The position of note class `g` in the class tables (`PHONES`, `NUCLEUS`),
/// which run from `MIN_NGEN` to `MAX_NGEN`.
fn class_index(g: i32) -> usize {
    (g - MIN_NGEN) as usize
}
/// The class the singer sings when the score names none: Do.
const DEFAULT_FALLBACK_CLASS: i32 = -2;
static DATA: &[u8] = include_bytes!("../../assets/voice.f32");
static FRICATIVES: &[u8] = include_bytes!("../../assets/fricatives.f32");
fn consonant_duration(c: usize) -> f64 {
    match c {
        3 => 0.060,
        4 => 0.065,
        _ => PRE[c],
    }
}
fn consonant(key: i32, c: usize, t: f64) -> f32 {
    if c != 3 && c != 4 {
        return unit((key - 60) as usize * STRIDE + c, t * 48000.0);
    }
    // Frication is unpitched. Preserve the natural noise spectrum instead of
    // pitch-shifting and time-compressing it with the voiced donor.
    let (start, len) = if c == 3 { (0, 3168) } else { (3168, 3408) };
    let p = t * 48000.0;
    if p < 0.0 || p >= (len - 1) as f64 {
        return 0.0;
    }
    let i = p.floor() as usize;
    let f = (p - i as f64) as f32;
    let read = |j: usize| {
        let b = (start + j) * 4;
        f32::from_le_bytes(FRICATIVES[b..b + 4].try_into().unwrap())
    };
    read(i) * (1.0 - f) + read(i + 1) * f
}
const VOICES: usize = 32;
#[derive(Clone, Copy)]
struct Voice {
    used: bool,
    id: i32,
    key: i32,
    class: i32,
    velocity: f32,
    at: u64,
    off: Option<u64>,
    release: f64,
    held: bool,
    handover: Option<(u64, f64, f32)>,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            used: false,
            id: -1,
            key: 60,
            class: -2,
            velocity: 0.7,
            at: 0,
            off: None,
            release: 0.020,
            held: false,
            handover: None,
        }
    }
}
impl Voice {
    // Score's 99-percent slurs leave a gap. The relative limit excludes its
    // 95-percent ordinary notes even at fast tempi; the absolute cap is bounded.
    fn join_window(&self, rate: f64) -> f64 {
        self.off
            .map(|off| ((off - self.at) as f64 / rate * 0.021).min(0.030))
            .unwrap_or(0.0)
    }
    fn release_gain(&self, clock: u64, rate: f64) -> f32 {
        if let Some((start, duration, level)) = self.handover {
            let f = ((clock - start) as f64 / rate / duration).min(1.0) as f32;
            return level * (1.0 - f * f * (3.0 - 2.0 * f));
        }
        self.off
            .map(|off| {
                let t = (clock - off) as f64 / rate;
                let hold = self.join_window(rate);
                let end = self.release.max(hold + 0.012);
                (1.0 - (t - hold).max(0.0) / (end - hold)).max(0.0) as f32
            })
            .unwrap_or(1.0)
    }
}
pub struct Singer {
    voices: [Voice; VOICES],
    rate: f64,
    clock: u64,
    pub fallback: i32,
    pub rejected: u64,
    pedal: bool,
}
fn unit(index: usize, position: f64) -> f32 {
    let (start, len) = UNITS[index];
    if position < 0.0 || position >= len as f64 - 1.0 {
        return 0.0;
    }
    let i = position.floor() as usize;
    let f = (position - i as f64) as f32;
    let read = |j: usize| {
        let b = (start + j) * 4;
        f32::from_le_bytes(DATA[b..b + 4].try_into().unwrap())
    };
    read(i) * (1.0 - f) + read(i + 1) * f
}
fn body(key: i32, vowel: usize, t: f64) -> f32 {
    let index = (key - 60) as usize * STRIDE + 7 + vowel;
    let (start, end, cross) = LOOPS[(key - 60) as usize * 8 + vowel];
    let (start, end, cross) = (start as f64, end as f64, cross as f64);
    let raw = t.max(0.0) * 48000.0;
    let p = if raw < end {
        raw
    } else {
        start + cross + (raw - end) % (end - start - cross)
    };
    if p < end - cross {
        unit(index, p)
    } else {
        // These correlated voice-cycle segments need constant-amplitude fades.
        // Equal-power fades would swell by up to 3 dB at each loop crossing.
        let linear = ((p - (end - cross)) / cross) as f32;
        let f = linear * linear * (3.0 - 2.0 * linear);
        unit(index, p) * (1.0 - f) + unit(index, start + p - (end - cross)) * f
    }
}
fn nucleus(key: i32, vowel: usize, consonant: usize, t: f64) -> f32 {
    // A donor's consonant-to-vowel transition belongs only to that consonant.
    // In particular the Mi donor's first 60 ms still contains nasal /m/.
    // Reassembled syllables enter the settled vowel; native joins retain their
    // recorded transition. The accepted body and sustain loops are unchanged.
    const DONOR_CONSONANT: [usize; 8] = [0, 1, 3, 2, 0, 4, 5, 6];
    let offset = if consonant == DONOR_CONSONANT[vowel] && vowel != 4 {
        0.0
    } else {
        0.080
    };
    body(key, vowel, t + offset)
}
impl Singer {
    pub fn new(rate: f64) -> Self {
        Self {
            voices: [Voice::default(); VOICES],
            rate,
            clock: 0,
            fallback: DEFAULT_FALLBACK_CLASS,
            rejected: 0,
            pedal: false,
        }
    }
    pub fn reset(&mut self) {
        self.voices = [Voice::default(); VOICES];
        self.clock = 0;
        self.pedal = false;
    }
    pub fn on(&mut self, id: i32, key: i32, tuning: f64, velocity: f32) {
        if !(60..=79).contains(&key)
            || !tuning.is_finite()
            || tuning.abs() > 0.01
            || !velocity.is_finite()
            || !(0.0..=1.0).contains(&velocity)
        {
            self.rejected += 1;
            return;
        }
        if velocity == 0.0 {
            self.off(id, key);
            return;
        }
        let slot = self
            .voices
            .iter()
            .position(|v| v.used && id >= 0 && v.id == id)
            .or_else(|| self.voices.iter().position(|v| !v.used));
        let Some(i) = slot else {
            self.rejected += 1;
            return;
        };
        self.voices[i] = Voice {
            used: true,
            id,
            key,
            class: self.fallback,
            velocity,
            at: self.clock,
            ..Voice::default()
        };
    }
    pub fn identity(&mut self, id: i32, normalized: f64) {
        if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
            self.rejected += 1;
            return;
        }
        let g = MIN_NGEN + (normalized * f64::from(MAX_NGEN - MIN_NGEN)).round() as i32;
        if !valid_class(g) {
            self.rejected += 1;
            return;
        }
        if let Some(v) = self
            .voices
            .iter_mut()
            .find(|v| v.used && v.id == id && v.at == self.clock)
        {
            v.class = g;
        }
    }
    pub fn off(&mut self, id: i32, key: i32) {
        if let Some(v) = self.voices.iter_mut().find(|v| {
            v.used
                && v.off.is_none()
                && if id >= 0 {
                    v.id == id
                } else {
                    v.id < 0 && v.key == key
                }
        }) {
            if self.pedal {
                v.held = true;
            } else {
                v.off = Some(self.clock);
                v.release = if PHONES[class_index(v.class)].1 == 5 {
                    0.080
                } else {
                    0.020
                };
            }
        }
    }
    pub fn sustain(&mut self, on: bool) {
        self.pedal = on;
        if !on {
            for v in &mut self.voices {
                if v.used && v.held {
                    v.held = false;
                    v.off = Some(self.clock);
                    v.release = 0.020;
                }
            }
        }
    }
    fn join_voices(&mut self) {
        // Only an unambiguous monophonic pair can join. Never infer voice
        // assignment from pitch or steal a sounding chord voice.
        let mut pair = [0; 2];
        let mut count = 0;
        for (i, v) in self.voices.iter().enumerate() {
            if v.used {
                if count == 2 {
                    return;
                }
                pair[count] = i;
                count += 1;
            }
        }
        if count != 2 {
            return;
        }
        if self.voices[pair[0]].at > self.voices[pair[1]].at {
            pair.swap(0, 1);
        }
        let old = self.voices[pair[0]];
        let new = self.voices[pair[1]];
        let Some(off) = old.off else {
            return;
        };
        if old.at == new.at
            || new.off.is_some()
            || old.handover.is_some()
            || old.held
            || self.pedal
            || (new.at != self.clock && off != self.clock)
        {
            return;
        }
        let distance = off.abs_diff(new.at) as f64 / self.rate;
        if distance > old.join_window(self.rate) + 0.5 / self.rate {
            return;
        }
        let consonant = PHONES[class_index(new.class)].0;
        let elapsed = (self.clock - new.at) as f64 / self.rate;
        let mut duration = consonant_duration(consonant) + 0.006 - elapsed;
        if PHONES[class_index(old.class)].1 == 5 {
            // Preserve enough release for the outgoing /ai/ to reach its glide.
            duration = duration.max(0.065 - (self.clock - off) as f64 / self.rate);
        }
        if duration <= 0.0 {
            return;
        }
        // Start at the current envelope level, never jump back up or anticipate
        // the host's NoteOff. A short smooth fade overlaps the new consonant.
        self.voices[pair[0]].handover = Some((
            self.clock,
            duration,
            old.release_gain(self.clock, self.rate),
        ));
    }
    pub fn sample(&mut self) -> f32 {
        self.join_voices();
        let mut sum = 0.0;
        for v in &mut self.voices {
            if !v.used {
                continue;
            }
            let t = (self.clock - v.at) as f64 / self.rate;
            let (c, vowel) = PHONES[class_index(v.class)];
            let pre = consonant_duration(c);
            let release_t = v.off.map(|off| (self.clock - off) as f64 / self.rate);
            let release = v.release_gain(self.clock, self.rate);
            if release <= 0.0 {
                v.used = false;
                continue;
            }
            let mut x = 0.0;
            let overlap = 0.006;
            if t < pre + overlap {
                x += consonant(v.key, c, t)
                    * (if t > pre {
                        1.0 - (t - pre) / overlap
                    } else {
                        1.0
                    }) as f32;
            }
            if t >= pre {
                let bt = t - pre;
                let value = match vowel {
                    0..=4 => nucleus(v.key, NUCLEUS[class_index(v.class)], c, bt),
                    5 => {
                        let f = release_t.map(|s| (s / 0.055).min(1.0)).unwrap_or(0.0) as f32;
                        nucleus(v.key, 2, c, bt) * (1.0 - f).sqrt()
                            + body(v.key, 3, bt + 0.080) * f.sqrt()
                    }
                    6 => {
                        let f = (bt / 0.065).min(1.0) as f32;
                        body(v.key, 3, bt + 0.080) * (1.0 - f).sqrt()
                            + nucleus(v.key, 4, c, bt) * f.sqrt()
                    }
                    _ => unreachable!(),
                };
                x += value * (bt / overlap).min(1.0) as f32;
            }
            let attack = (t / 0.002).min(1.0) as f32;
            // Velocity gives consonants and the vowel entrance more emphasis,
            // then settles to the unchanged human vowel within 60 ms.
            let entrance = (1.0 - (t - pre).max(0.0) / 0.060).max(0.0) as f32;
            let emphasis = 1.0 + (0.65 + 0.70 * v.velocity - 1.0) * entrance;
            sum += x * attack * emphasis * release * v.velocity * 0.55;
        }
        self.clock += 1;
        sum.tanh()
    }
}
// TEST BUILD: #[no_mangle] removed
pub extern "C" fn singer_new(rate: f64) -> *mut Singer {
    if !rate.is_finite() || !(22050.0..=192000.0).contains(&rate) {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(Singer::new(rate)))
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_free(p: *mut Singer) {
    if !p.is_null() {
        drop(Box::from_raw(p))
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_reset(p: *mut Singer) {
    if let Some(s) = p.as_mut() {
        s.reset()
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_on(p: *mut Singer, id: i32, key: i32, tuning: f64, velocity: f32) {
    if let Some(s) = p.as_mut() {
        s.on(id, key, tuning, velocity)
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_off(p: *mut Singer, id: i32, key: i32) {
    if let Some(s) = p.as_mut() {
        s.off(id, key)
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_identity(p: *mut Singer, id: i32, value: f64) {
    if let Some(s) = p.as_mut() {
        s.identity(id, value)
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_sustain(p: *mut Singer, value: bool) {
    if let Some(s) = p.as_mut() {
        s.sustain(value)
    }
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_fallback(p: *mut Singer, g: i32) {
    if let Some(s) = p.as_mut() {
        if valid_class(g) {
            s.fallback = g
        }
    }
}
/// The lowest note class the singer sings (`MIN_NGEN`, written by `build.rs`
/// from the Kernel); the plug-in maps its note-class parameter from it.
// TEST BUILD: #[no_mangle] removed
pub extern "C" fn singer_class_min() -> i32 {
    MIN_NGEN
}
/// The number of steps from the lowest to the highest note class
/// (`MAX_NGEN - MIN_NGEN`).
// TEST BUILD: #[no_mangle] removed
pub extern "C" fn singer_class_span() -> i32 {
    MAX_NGEN - MIN_NGEN
}
/// The class the singer sings when the score names none.
// TEST BUILD: #[no_mangle] removed
pub extern "C" fn singer_default_class() -> i32 {
    DEFAULT_FALLBACK_CLASS
}
// TEST BUILD: #[no_mangle] removed
pub unsafe extern "C" fn singer_next(p: *mut Singer) -> f32 {
    p.as_mut().map(|s| s.sample()).unwrap_or(0.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fricatives_have_audible_energy_at_note_on() {
        for key in 60..=79 {
            for g in [4, 6] {
                // Fi and Si: deliberately the same vowel and pitch.
                let mut s = Singer::new(48000.0);
                s.fallback = g;
                s.on(1, key, 0.0, 0.7);
                let samples: Vec<_> = (0..1536).map(|_| s.sample()).collect();
                let rms = (samples[96..].iter().map(|x| x * x).sum::<f32>() / 1440.0).sqrt();
                assert!(rms > 0.020, "weak frication: key={key}, g={g}, rms={rms}");
            }
        }
    }
    #[test]
    fn non_m_ee_entrance_contains_vowel_harmonics() {
        // A nasal murmur lacks the upper harmonics of the later open /i/.
        // This signal proxy guards the source segmentation, not intelligibility.
        for key in 60..=79 {
            for c in [0, 1, 3, 4, 5] {
                let x: Vec<_> = (384..1344)
                    .map(|i| nucleus(key, 3, c, i as f64 / 48000.0))
                    .collect();
                let difference: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
                let energy: f32 = x.iter().map(|v| v * v).sum();
                assert!(
                    difference / energy > 0.012,
                    "nasal entrance: key={key}, c={c}"
                );
            }
        }
    }
    #[test]
    fn every_class_starts_at_note_on_and_releases_cleanly() {
        for rate in [44100.0, 48000.0, 96000.0] {
            for g in MIN_NGEN..=MAX_NGEN {
                let mut s = Singer::new(rate);
                s.fallback = g;
                assert_eq!(s.sample(), 0.0);
                s.on(1, 68, 0.0, 0.7);
                let first: Vec<_> = (0..(rate * 0.005) as usize).map(|_| s.sample()).collect();
                assert!(
                    first.iter().any(|x| x.abs() > 0.00001),
                    "missing onset g={g}"
                );
                // Sixteenth at 100 bpm includes every donor join and release glide.
                advance(&mut s, 0.1375);
                s.off(1, 68);
                for _ in 0..(rate * 0.12) as usize {
                    let x = s.sample();
                    assert!(x.is_finite() && x.abs() < 1.0);
                }
                assert_eq!(s.sample(), 0.0, "unreleased class g={g}");
            }
        }
    }
    #[test]
    fn native_vowel_joins_keep_the_accepted_recording() {
        for (vowel, c) in [(0, 0), (1, 1), (2, 3), (3, 2), (5, 4), (6, 5), (7, 6)] {
            for key in 60..=79 {
                for i in [0, 311, 733, 3711, 33000, 96000] {
                    let t = i as f64 / 48000.0;
                    assert_eq!(nucleus(key, vowel, c, t), body(key, vowel, t));
                }
            }
        }
    }
    #[test]
    fn rejects_non_tet_and_outside_range() {
        let mut s = Singer::new(48000.0);
        s.on(1, 59, 0.0, 0.8);
        s.on(2, 60, 10.0, 0.8);
        assert_eq!(s.rejected, 2);
        assert_eq!(s.sample(), 0.0)
    }
    #[test]
    fn all_classes_have_canonical_dispatch() {
        assert_eq!(PHONES.len(), 35);
        for g in MIN_NGEN..=MAX_NGEN {
            assert!(valid_class(g));
        }
    }
    #[test]
    fn note_id_releases_only_matching_unison() {
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.8);
        s.on(2, 60, 0.0, 0.8);
        s.off(1, 60);
        for _ in 0..2000 {
            s.sample();
        }
        assert!(!s.voices[0].used);
        assert!(s.voices[1].used)
    }
    #[test]
    fn reset_silences() {
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.8);
        for _ in 0..1000 {
            s.sample();
        }
        s.reset();
        assert!((0..2000).all(|_| s.sample() == 0.0));
    }
    #[test]
    fn sustain_holds_then_releases() {
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.8);
        s.sustain(true);
        s.off(1, 60);
        for _ in 0..4000 {
            s.sample();
        }
        assert!(s.voices[0].used);
        s.sustain(false);
        for _ in 0..4000 {
            s.sample();
        }
        assert!(!s.voices[0].used);
    }
    #[test]
    fn voice_capacity_is_bounded_and_output_finite() {
        let mut s = Singer::new(48000.0);
        for id in 0..33 {
            s.on(id, 60, 0.0, 1.0);
        }
        assert_eq!(s.rejected, 1);
        for _ in 0..48000 {
            let x = s.sample();
            assert!(x.is_finite() && x.abs() <= 1.0);
        }
    }
    fn advance(s: &mut Singer, seconds: f64) {
        for _ in 0..(seconds * s.rate).round() as usize {
            s.sample();
        }
    }
    #[test]
    fn slur_gap_keeps_outgoing_vowel_until_incoming_vowel() {
        for (rate, duration, gap) in [
            (44100.0, 0.594, 0.006),
            (48000.0, 0.594, 0.006),
            (96000.0, 0.594, 0.006),
            (48000.0, 2.376, 0.024),
        ] {
            let mut s = Singer::new(rate);
            s.on(1, 60, 0.0, 0.6);
            advance(&mut s, duration);
            s.off(1, 60);
            advance(&mut s, gap);
            s.on(2, 62, 0.0, 0.6);
            advance(&mut s, 0.023);
            assert!(s.voices[0].used, "outgoing vowel missing at {rate} Hz");
            advance(&mut s, 0.030);
            assert!(!s.voices[0].used);
            assert!(s.voices[1].used);
        }
    }
    #[test]
    fn close_overlap_handover_waits_for_host_note_off() {
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.6);
        advance(&mut s, 0.6);
        s.on(2, 62, 0.0, 0.6);
        advance(&mut s, 0.006);
        assert!(s.voices[0].off.is_none());
        s.off(1, 60);
        advance(&mut s, 0.022);
        assert!(s.voices[0].used);
        advance(&mut s, 0.030);
        assert!(!s.voices[0].used);
    }
    #[test]
    fn ordinary_fast_notes_and_chords_do_not_join() {
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.6);
        advance(&mut s, 0.1425); // ordinary 95-percent sixteenth at 100 bpm
        s.off(1, 60);
        advance(&mut s, 0.0075);
        s.on(2, 62, 0.0, 0.6);
        advance(&mut s, 0.023);
        assert!(!s.voices[0].used);
        s.reset();
        s.on(1, 60, 0.0, 0.6);
        s.on(2, 64, 0.0, 0.6);
        advance(&mut s, 0.594);
        s.off(1, 60);
        s.off(2, 64);
        advance(&mut s, 0.006);
        s.on(3, 62, 0.0, 0.6);
        advance(&mut s, 0.025);
        assert!(!s.voices[0].used && !s.voices[1].used);
    }
    #[test]
    fn velocity_shapes_attack_but_preserves_sustained_voice() {
        let mut soft = Singer::new(48000.0);
        let mut strong = Singer::new(48000.0);
        soft.on(1, 60, 0.0, 0.3);
        strong.on(1, 60, 0.0, 0.9);
        let mut early = [0.0_f64; 2];
        let mut late = [0.0_f64; 2];
        for i in 0..14400 {
            // Remove output soft limiting and velocity to measure attack emphasis alone.
            let values = [soft.sample().atanh() / 0.3, strong.sample().atanh() / 0.9];
            for j in 0..2 {
                if i < 1344 {
                    early[j] += (values[j] as f64).powi(2);
                }
                if i > 9600 {
                    late[j] += (values[j] as f64).powi(2);
                }
            }
        }
        assert!((early[1] / early[0]).sqrt() > 1.2);
        assert!(((late[1] / late[0]).sqrt() - 1.0).abs() < 0.0001);
    }
    #[test]
    fn consonant_never_precedes_host_note_on() {
        let mut s = Singer::new(48000.0);
        for _ in 0..4800 {
            assert_eq!(s.sample(), 0.0);
        }
        s.on(1, 60, 0.0, 0.6);
        let first = (0..240).find(|_| s.sample().abs() > 0.00001);
        assert!(
            first.is_some(),
            "consonant must start within 5 ms, without vowel anchoring"
        );
    }
    #[test]
    fn handover_preserves_outgoing_diphthong_glide() {
        let mut s = Singer::new(48000.0);
        s.fallback = PHONES.iter().position(|p| p.1 == 5).unwrap() as i32 + MIN_NGEN;
        s.on(1, 60, 0.0, 0.6);
        advance(&mut s, 0.594);
        s.off(1, 60);
        advance(&mut s, 0.006);
        s.fallback = -2;
        s.on(2, 62, 0.0, 0.6);
        advance(&mut s, 0.050);
        assert!(
            s.voices[0].used,
            "glide must not be truncated by new consonant"
        );
        advance(&mut s, 0.040);
        assert!(!s.voices[0].used);
    }
}
