// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
// Bounded sampled instrument; no application integration.
mod bank;
use bank::{LOOPS, NUCLEUS, PHONES, PRE, STRIDE, UNITS};
use std::f64::consts::LN_2;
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
static DATA: &[u8] = include_bytes!("../assets/voice.f32");
static FRICATIVES: &[u8] = include_bytes!("../assets/fricatives.f32");
/// The bytes of the voice compiled into this library: the prepared vowels
/// and consonants and the noise of "f" and "s".
pub fn voice_bytes() -> usize {
    DATA.len() + FRICATIVES.len()
}
/// Read one byte of every page of the voice. The voice is part of the
/// library's file, and the system brings each page of it into memory when it
/// is first read: for a note, on the thread that renders. A host that cannot
/// wait there calls this once on a control thread before the first note, so
/// that the pages are in memory already (the system may still drop them
/// later if memory runs short). It asks for no memory and takes no lock.
/// Returns the sum of the bytes read, so that the reads are made.
pub fn touch_voice() -> u64 {
    let mut sum = 0;
    for bytes in [DATA, FRICATIVES] {
        // Pages are 4,096 bytes or a multiple of that.
        for byte in bytes.iter().step_by(4096).chain(bytes.last()) {
            sum += u64::from(std::hint::black_box(*byte));
        }
    }
    sum
}
fn consonant_duration(c: usize) -> f64 {
    match c {
        3 => 0.060,
        4 => 0.065,
        _ => PRE[c],
    }
}
fn consonant(key: i32, c: usize, t: f64, pass: Pass) -> f32 {
    if c != 3 && c != 4 {
        return unit((key - LOWEST_KEY) as usize * STRIDE + c, t * 48000.0, pass);
    }
    // Frication is unpitched: one natural noise recording serves every key,
    // not the voiced donor's. It is read at bank time `t`, at the key's rate:
    // exactly real time for a key of the recorded range at tuning 0, within
    // about 3 percent of it inside the bank, and outside the bank at the
    // stretched rate, so its spectrum then moves with the pitch (three
    // octaves down at Do₋₃).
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
    passed(read(i) * (1.0 - f) + read(i + 1) * f, read, len, p, pass)
}
/// The prepared keys: the 12-edo (equal division of the octave into 12
/// steps) pitches of MIDI keys 60 to 79 with A = 440 Hz, Do₀ to So₁.
const LOWEST_KEY: i32 = 60;
const HIGHEST_KEY: i32 = 79;
/// A new note reads its nearest prepared key: the crossover between two
/// neighbouring keys lies halfway, 50 cents from each.
pub const CROSSOVER_CENTS: f64 = 50.0;
/// A held note keeps its key until its pitch lies this far past the
/// crossover, so a note held at the crossover, or a vibrato across it, does
/// not swap keys back and forth.
pub const HYSTERESIS_CENTS: f64 = 5.0;
/// Inside the bank and outside a key change, no key is read further than
/// this from its prepared pitch. A pitch further than this from the key
/// being read starts a key change, straight to the key nearest the pitch.
/// Outside the bank the nearest key is the edge key, read at whatever rate
/// the pitch asks.
pub const MAX_SHIFT_CENTS: f64 = CROSSOVER_CENTS + HYSTERESIS_CENTS;
/// A key change first measures, over this many periods of the sung pitch,
/// the phase of the incoming key against the outgoing one: 15.8 ms at 253 Hz,
/// the lowest pitch at which one key gives way to its neighbour, and up to
/// 122 ms when a jump lands far below the bank. Four periods rather than two keep the
/// crossing level within 0.94 to 1.01 for every vowel family measured. If the pitch has come back within
/// `MAX_SHIFT_CENTS` of the outgoing key by then, the change is cancelled.
pub const MEASURE_PERIODS: f64 = 4.0;
/// Then the outgoing key fades out while the incoming key fades in, both
/// sounding the same pitch at the same point of the syllable. 20 ms is more
/// than two periods of the lowest reachable pitch (253 Hz, 3.9 ms), so the
/// fade is a level change rather than a click. One key change therefore
/// lasts four periods of the sung pitch plus 20 ms: 35.8 ms at most while
/// the pitch stays above 253 Hz, 142 ms at most anywhere. During it the
/// outgoing key, and while it is measured the key being read, sing the asked
/// pitch however far it moves; so inside the bank a key is read at most 50
/// cents plus the distance the pitch moves in two key changes from its
/// prepared pitch, and within two key changes of the pitch coming to rest
/// only the key nearest it sounds.
pub const CROSSFADE_SECONDS: f64 = 0.020;
/// The lowest pitch MeloSinger sings: Do₋₃ at MeloPresto Jammer's default
/// Reference Pitch, the lowest note-button of its default button-field.
/// Below the bank, key 60 is read slower, at the rate the pitch asks. The
/// owner has heard this only down to Do₋₁ (130.8 Hz); change this one
/// constant to change the limit.
pub const LOWEST_HZ: f64 = 32.7;
/// The highest pitch MeloSinger sings: Mi₃ at MeloPresto Jammer's default
/// Reference Pitch, the highest note-button of its default button-field.
/// Above the bank, key 79 is read faster. The owner has heard this only up
/// to Do₂ (1046.5 Hz); change this one constant to change the limit.
pub const HIGHEST_HZ: f64 = 2637.0;
/// Where the plain reading ends: `CROSSOVER_CENTS` (50) outside the recorded
/// range (keys 60 to 79, Do₀ to So₁), at 5950 and 7950 cents. Between them a
/// note is read exactly as before the two switches below existed: the
/// recording at the rate the pitch asks, the consonant with it, and no
/// low-pass. Within 50 cents of a key the stretch changes a consonant's
/// length by under 3 percent, as it does for every key inside the bank; and
/// MeloPresto Jammer's default Reference Pitch (293.660004 Hz) puts every
/// note 0.028 cent below its key, so its Do₀ lies just below key 60 and
/// must sing as key 60 does. The edges lie 50 cents from every 12-edo
/// (equal division of the octave into 12 steps) pitch at A = 440 Hz, so no
/// rounding of such a pitch can put it on the other side.
const PLAIN_LOWEST_CENTS: f64 = LOWEST_KEY as f64 * 100.0 - CROSSOVER_CENTS;
const PLAIN_HIGHEST_CENTS: f64 = HIGHEST_KEY as f64 * 100.0 + CROSSOVER_CENTS;
/// Whether a pitch, in cents above MIDI key 0, is read plainly.
fn plainly_read(cents: f64) -> bool {
    (PLAIN_LOWEST_CENTS..=PLAIN_HIGHEST_CENTS).contains(&cents)
}
/// The switch for consonants beyond the plain reading. On: a note whose
/// pitch at its start lies more than 50 cents below key 60 or above key 79
/// sings its consonant at the recorded length and at the note's pitch, and
/// its vowel follows at once (`Onset`). Off: the consonant stretches in time
/// with everything else read from the recording, as the owner heard on
/// 2026-11-25 between Do₋₁ and Do₂. A note that starts within the plain
/// reading is sung the same either way. Change this one constant to change
/// it back.
pub const CONSONANTS_AT_RECORDED_LENGTH: bool = true;
/// The switch for the low-pass above the plain reading. On: while a note's
/// pitch lies more than 50 cents above key 79 (So₁), the recording is
/// low-passed as it is read faster than it was recorded, so that less of it
/// folds back below half the sample rate (`low_passed`). Off: it is read
/// with linear interpolation alone, as before. A note at or below 7950 cents
/// is read the same either way. Change this one constant to change it back.
pub const LOW_PASS_ABOVE_THE_RECORDED_RANGE: bool = true;
/// How one read of the recording is made: the bank samples it advances per
/// rendered sample as far as the low-pass serves them, and the share of the
/// low-passed read in it (0 for every note at or below 7950 cents, and with
/// the switch off).
#[derive(Clone, Copy)]
struct Pass {
    step: f64,
    share: f32,
}
/// The read every note within the plain reading gets, and the noise of "f"
/// and "s" wherever it is read at its recorded speed.
const PLAIN: Pass = Pass {
    step: 1.0,
    share: 0.0,
};
/// The pitch of key 79, the highest prepared key, in hertz: 440 times 2 to
/// the 10/12 (a test holds it to `prepared_hz`).
const HIGHEST_KEY_HZ: f64 = 783.990_871_963_498_5;
/// The fastest a note at rest is read: `HIGHEST_HZ` from key 79, 3.36 times
/// the recorded rate.
const FASTEST_READ: f64 = HIGHEST_HZ / HIGHEST_KEY_HZ;
impl Pass {
    /// The read of a reader at `ratio` for a note at `cents`. During a key
    /// change the outgoing key sings the asked pitch however far that lies
    /// from it, so after a jump from low in the bank to the top a key is
    /// read for the length of the change (four periods and 20 ms) up to ten
    /// times its rate, three times faster than key 79 is ever read. The
    /// low-pass serves such a read as it serves the fastest read at rest
    /// (`FASTEST_READ`), with a window no wider: that bounds the work of one
    /// read whatever the jump, and of the outgoing key, as it fades out,
    /// what the read puts between half the sample rate and the read's rate
    /// over `FASTEST_READ` times that still folds back.
    fn of(ratio: f64, cents: f64, rate: f64) -> Self {
        Self {
            step: (ratio * 48000.0 / rate).min(FASTEST_READ * 48000.0 / rate),
            share: low_pass_share(cents),
        }
    }
}
/// The most units of the bank a voice reads per rendered sample: two
/// syllable reads, each a consonant and a vowel of up to four units (the "y"
/// and "w" syllables blend two vowels, each across a loop's crossfade).
pub const UNIT_READS_PER_SAMPLE: u64 = 10;
/// The low-pass comes in over this many cents above 7950 cents, so that a
/// held note crosses the end of the plain reading without a step.
pub const LOW_PASS_BLEND_CENTS: f64 = 100.0;
fn low_pass_share(cents: f64) -> f32 {
    let above = cents - PLAIN_HIGHEST_CENTS;
    if !LOW_PASS_ABOVE_THE_RECORDED_RANGE || above <= 0.0 {
        0.0
    } else {
        (above / LOW_PASS_BLEND_CENTS).min(1.0) as f32
    }
}
/// The low-pass is a sinc with its first zero crossing at `1 / (2 *
/// LOW_PASS_CUTOFF)` rendered samples, under a raised-cosine window
/// `LOW_PASS_ZEROS` zero crossings wide each side: the low-pass of the
/// audition of 2026-11-25. Its half-amplitude point is `LOW_PASS_CUTOFF`
/// times the sample rate (21.6 kHz at 48 kHz).
pub const LOW_PASS_CUTOFF: f64 = 0.45;
pub const LOW_PASS_ZEROS: usize = 4;
/// The most bank samples one low-passed read of a unit takes, at sample rate
/// `rate`, whatever the rate of the read: the window's width at the fastest
/// read the low-pass serves, `FASTEST_READ` (66 at 22.05 kHz, 33 at
/// 44.1 kHz, 30 at 48 kHz, 15 at 96 kHz). At a sample rate so high that
/// even that read advances no more than one bank sample per rendered
/// sample (above 161 kHz), nothing is low-passed and it is 0.
pub fn low_pass_taps(rate: f64) -> usize {
    let step = FASTEST_READ * 48000.0 / rate;
    if step <= 1.0 {
        0
    } else {
        (LOW_PASS_ZEROS as f64 * step / LOW_PASS_CUTOFF).floor() as usize + 1
    }
}
/// The window's table: `KERNEL_STEPS` entries per zero crossing.
const KERNEL_STEPS: usize = 256;
const KERNEL_LEN: usize = LOW_PASS_ZEROS * KERNEL_STEPS + 2;
/// The sine of pi times `x`, for the table, which is made when the core is
/// compiled: a series, because the compiler has no sine of its own there.
const fn sin_pi(x: f64) -> f64 {
    let mut y = x - 2.0 * ((x / 2.0) as i64) as f64;
    let mut sign = 1.0;
    if y >= 1.0 {
        y -= 1.0;
        sign = -1.0;
    }
    if y > 0.5 {
        y = 1.0 - y;
    }
    let z = std::f64::consts::PI * y;
    let (mut term, mut sum, mut n) = (z, z, 1.0);
    while n < 19.0 {
        term *= -z * z / ((n + 1.0) * (n + 2.0));
        sum += term;
        n += 2.0;
    }
    sign * sum
}
const fn kernel() -> [f32; KERNEL_LEN] {
    let mut table = [0.0f32; KERNEL_LEN];
    let mut i = 0;
    while i <= LOW_PASS_ZEROS * KERNEL_STEPS {
        let x = i as f64 / KERNEL_STEPS as f64;
        let sinc = if i == 0 {
            1.0
        } else {
            sin_pi(x) / (std::f64::consts::PI * x)
        };
        // cos(pi x / (2 ZEROS)) = sin(pi (1/2 - x / (2 ZEROS)))
        let window = sin_pi(0.5 - x / (2.0 * LOW_PASS_ZEROS as f64));
        table[i] = (sinc * window * window) as f32;
        i += 1;
    }
    table
}
static KERNEL: [f32; KERNEL_LEN] = kernel();
/// A low-passed read of `len` bank samples at `position`, for a read that
/// advances `step` bank samples per rendered sample: the weighted mean of
/// the samples under the window, at most `low_pass_taps` of them. It keeps
/// nothing between calls and asks for no memory.
fn low_passed(read: impl Fn(usize) -> f32, len: usize, position: f64, step: f64) -> f32 {
    let scale = 2.0 * LOW_PASS_CUTOFF / step;
    let half = LOW_PASS_ZEROS as f64 / scale;
    let lo = (position - half).ceil().max(0.0) as usize;
    let hi = ((position + half).floor() as usize).min(len - 1);
    #[cfg(test)]
    tests::count_taps((hi + 1).saturating_sub(lo) as u64);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for j in lo..=hi {
        let x = ((j as f64 - position) * scale).abs() * KERNEL_STEPS as f64;
        let i = (x as usize).min(KERNEL_LEN - 2);
        let w = KERNEL[i] + (KERNEL[i + 1] - KERNEL[i]) * (x - i as f64) as f32;
        sum += read(j) * w;
        weight += w;
    }
    if weight.abs() < 1e-6 {
        0.0
    } else {
        sum / weight
    }
}
/// Blend the plain read with the low-passed one by the read's share.
fn passed(plain: f32, read: impl Fn(usize) -> f32, len: usize, position: f64, pass: Pass) -> f32 {
    if pass.share <= 0.0 || pass.step <= 1.0 {
        return plain;
    }
    let low = low_passed(read, len, position, pass.step);
    if pass.share >= 1.0 {
        low
    } else {
        plain * (1.0 - pass.share) + low * pass.share
    }
}
/// Why a note or a new pitch was not sung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The pitch lies outside `LOWEST_HZ` to `HIGHEST_HZ`.
    OutOfRange = 1,
    /// A pitch that is not a positive finite number, a note-class outside
    /// the catalogue, a velocity outside (0, 1], or a negative note id.
    Invalid = 2,
    /// All 32 voices are sounding.
    NoVoice = 3,
    /// No sounding note has this id.
    UnknownNote = 4,
}
/// Cents above MIDI key 0 (A = 440 Hz is 6900).
fn cents_of(hz: f64) -> f64 {
    6900.0 + 1200.0 * (hz / 440.0).ln() / LN_2
}
fn reachable(cents: f64) -> bool {
    cents.is_finite() && (cents_of(LOWEST_HZ)..=cents_of(HIGHEST_HZ)).contains(&cents)
}
fn nearest_key(cents: f64) -> i32 {
    ((cents / 100.0).round() as i32).clamp(LOWEST_KEY, HIGHEST_KEY)
}
/// Reads one prepared key at a changed rate. Bank time is the time in the
/// prepared recording; it runs at `ratio` times real time, so the key sounds
/// `ratio` times its prepared pitch. Rebasing on each new pitch keeps it
/// continuous. `shift` is the phase alignment of the last key change: it is
/// chosen afresh at each change against the unshifted bank time, never
/// added to an earlier one, and lies within half a period of the key. With no
/// new pitch, ratio 1 and no shift, bank time is exactly the accepted core's
/// time since NoteOn, so a host note on a key of the recorded range at
/// tuning 0 renders unchanged.
#[derive(Clone, Copy)]
struct Reader {
    key: i32,
    ratio: f64,
    base_tau: f64,
    base_clock: u64,
    shift: f64,
}
impl Reader {
    fn new(key: i32, cents: f64, clock: u64, tau: f64) -> Self {
        Self {
            key,
            ratio: Self::ratio(key, cents),
            base_tau: tau,
            base_clock: clock,
            shift: 0.0,
        }
    }
    fn ratio(key: i32, cents: f64) -> f64 {
        2f64.powf((cents - f64::from(key) * 100.0) / 1200.0)
    }
    /// Bank time without the alignment shift.
    fn nominal(&self, clock: u64, rate: f64) -> f64 {
        self.base_tau + ((clock - self.base_clock) as f64 / rate) * self.ratio
    }
    fn tau(&self, clock: u64, rate: f64) -> f64 {
        self.nominal(clock, rate) + self.shift
    }
    fn retune(&mut self, cents: f64, clock: u64, rate: f64) {
        // A vowel still waiting for its consonant (`Onset`) has not begun:
        // it only takes the new pitch.
        if clock >= self.base_clock {
            self.base_tau = self.nominal(clock, rate);
            self.base_clock = clock;
        }
        self.ratio = Self::ratio(self.key, cents);
    }
}
fn prepared_hz(key: i32) -> f64 {
    440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0)
}
/// A complex number, for the phase measurement of a key change.
type Complex = (f64, f64);
fn times(a: Complex, b: Complex) -> Complex {
    #[cfg(test)]
    tests::count_products(1);
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
/// The ceiling of the key-change arithmetic per sounding voice per rendered
/// sample, counting the retune calls before the sample, beside the ceiling of
/// two bank reads: complex products (`SHIFTS_PER_SAMPLE` shifts of up to
/// `HARMONICS` harmonics, two products each, while the shift is chosen; at
/// most 3 per harmonic plus 1 while measuring, and 2 per harmonic more in the
/// sample a measurement ends)...
pub const OPS_PER_SAMPLE: u64 = (SHIFTS_PER_SAMPLE * HARMONICS * 2) as u64;
/// ...and sine-cosine pairs: one in a retune during a measurement, one in
/// the sample a measurement ends.
pub const TRIG_PER_SAMPLE: u64 = 2;
/// The samples a key change measures for, at the sung pitch `hz`.
fn measure_samples(hz: f64, rate: f64) -> u64 {
    (MEASURE_PERIODS * rate / hz).ceil() as u64
}
/// The recordings were made at 44.1 kHz: nothing in the bank lies above
/// 22,050 Hz.
const SOURCE_BAND_HZ: f64 = 22050.0;
/// The harmonics of the sung pitch `hz` the alignment may use: those below
/// half the sample rate, and whose place in the recording of `key` lies
/// below the recording's band. With none, a key change is made without
/// alignment: the incoming key is read from the outgoing key's unshifted
/// bank time.
fn usable_harmonics(hz: f64, key: i32, rate: f64) -> usize {
    (1..=HARMONICS)
        .take_while(|h| {
            *h as f64 * hz < rate / 2.0 && *h as f64 * prepared_hz(key) < SOURCE_BAND_HZ
        })
        .count()
}
/// How a voice is changing key. Stored inline in each of the fixed 32
/// voices: boxing the larger variant would ask for memory on the audio path.
#[derive(Clone, Copy)]
#[allow(clippy::large_enum_variant)]
enum Change {
    Steady,
    /// Reading the incoming key unheard beside the outgoing one, summing the
    /// first `HARMONICS` harmonics of each against phasors at the sung pitch,
    /// until `until`.
    Measuring {
        incoming: Reader,
        until: u64,
        harmonics: usize,
        outgoing_sum: [Complex; HARMONICS],
        incoming_sum: [Complex; HARMONICS],
        phasor: Complex,
        step: Complex,
    },
    /// The outgoing key fading out since `at`; while `search` runs the
    /// incoming key is silent.
    Fading {
        outgoing: Reader,
        at: u64,
        search: Option<Search>,
    },
}
/// The rotation per output sample of a phasor at `hz`.
fn phasor_step(hz: f64, rate: f64) -> Complex {
    #[cfg(test)]
    tests::count_trig();
    let w = 2.0 * std::f64::consts::PI * hz / rate;
    (w.cos(), -w.sin())
}
/// A key change aligns the first eight harmonics of the two keys.
const HARMONICS: usize = 8;
/// It tries this many shifts across one period of the incoming key...
const SHIFTS: usize = 64;
/// ...this many in each of the first samples of the fade, while the
/// incoming key is still silent (8 samples: at most 0.37 ms, in which a
/// 20 ms fade would have given the incoming key at most 0.001 of its level).
const SHIFTS_PER_SAMPLE: usize = 8;
/// The choice of a key change's alignment shift, spread over the first
/// samples of its fade.
#[derive(Clone, Copy)]
struct Search {
    cross: [Complex; HARMONICS],
    turn: [Complex; HARMONICS],
    step: [Complex; HARMONICS],
    harmonics: usize,
    next: usize,
    best: usize,
    best_score: f64,
    /// Where the incoming key was read during the measurement, against the
    /// outgoing key's unshifted bank time at the fade's start.
    offset: f64,
}
/// "f" and "s" are noise, one recording for every key.
fn unpitched(consonant: usize) -> bool {
    consonant == 3 || consonant == 4
}
const OVERLAP: f64 = 0.006;
const VOICES: usize = 32;
#[derive(Clone, Copy)]
struct Voice {
    used: bool,
    id: i32,
    /// The host's key, for NoteOff without a note id.
    key: i32,
    /// The sung pitch, in cents above MIDI key 0.
    cents: f64,
    reader: Reader,
    change: Change,
    class: i32,
    velocity: f32,
    at: u64,
    off: Option<u64>,
    release: f64,
    held: bool,
    handover: Option<(u64, f64, f32)>,
    /// The consonant of a note that started beyond the plain reading.
    onset: Option<Onset>,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            used: false,
            id: -1,
            key: 60,
            cents: 6000.0,
            reader: Reader::new(60, 6000.0, 0, 0.0),
            change: Change::Steady,
            class: -2,
            velocity: 0.7,
            at: 0,
            off: None,
            release: 0.020,
            held: false,
            handover: None,
            onset: None,
        }
    }
}
impl Voice {
    fn sung_hz(&self) -> f64 {
        440.0 * 2f64.powf((self.cents - 6900.0) / 1200.0)
    }
    /// Sing this note's consonant at its recorded length: the vowel's reader
    /// waits at the vowel's start until the consonant's length has passed.
    fn sing_consonant_at_recorded_length(&mut self, clock: u64, rate: f64) {
        let onset = Onset::new(self.reader.key, self.cents, self.class, clock, rate);
        let pre = consonant_duration(PHONES[class_index(self.class)].0);
        self.reader = Reader::new(self.reader.key, self.cents, onset.vowel_at, pre);
        self.onset = Some(onset);
    }
    /// Begin a key change, straight to the key nearest the pitch, once the
    /// pitch lies more than `MAX_SHIFT_CENTS` from the key being read. One
    /// change at a time; another is considered when it ends.
    fn retarget(&mut self, clock: u64, rate: f64) {
        if !matches!(self.change, Change::Steady) {
            return;
        }
        // A consonant sung at its recorded length is read from the key the
        // note started on; a key change waits for the vowel.
        if self.onset.is_some_and(|o| clock < o.vowel_at) {
            return;
        }
        let shift = self.cents - f64::from(self.reader.key) * 100.0;
        if shift.abs() <= MAX_SHIFT_CENTS {
            return;
        }
        let key = nearest_key(self.cents);
        if key == self.reader.key {
            return;
        }
        let mut incoming = Reader::new(key, self.cents, clock, self.reader.nominal(clock, rate));
        let (c, _) = PHONES[class_index(self.class)];
        if unpitched(c) && self.reader.tau(clock, rate) < consonant_duration(c) + OVERLAP {
            // The noise is the same for every key: change at once and keep
            // reading it from the same place. The vowel fades as usual.
            incoming.shift = self.reader.shift;
            self.change = Change::Fading {
                outgoing: self.reader,
                at: clock,
                search: None,
            };
            self.reader = incoming;
            return;
        }
        let hz = self.sung_hz();
        self.change = Change::Measuring {
            incoming,
            until: clock + measure_samples(hz, rate),
            harmonics: usable_harmonics(hz, key, rate),
            outgoing_sum: [(0.0, 0.0); HARMONICS],
            incoming_sum: [(0.0, 0.0); HARMONICS],
            phasor: (1.0, 0.0),
            step: phasor_step(hz, rate),
        };
    }
    /// End a measurement. The change is cancelled if the pitch is back within
    /// `MAX_SHIFT_CENTS` of the outgoing key. It is abandoned unheard, and
    /// another begun toward the key the pitch asks for (`retarget`), if the
    /// pitch has gone past the outgoing key the other way, or has left the
    /// bank for a key other than the incoming one: outside the bank no key
    /// but the edge key fades in. If the pitch has moved on the same way
    /// inside the bank, the incoming key, which lies between, is kept and the
    /// next change follows when this one ends; restarting there would never
    /// finish in a fast glide. Else, and then, the fade begins at once, the incoming
    /// key silent while the shift is chosen over its first samples: the
    /// shift, of `SHIFTS` across one period of the incoming key, that best
    /// matches the two keys' usable harmonics, the cross-spectrum form of a
    /// waveform correlation, costing no read of the bank.
    fn finish_measuring(
        &mut self,
        clock: u64,
        rate: f64,
        outgoing: [Complex; HARMONICS],
        incoming_sum: [Complex; HARMONICS],
        incoming: Reader,
        harmonics: usize,
    ) {
        let outgoing_key = f64::from(self.reader.key) * 100.0;
        let asked = nearest_key(self.cents);
        let toward = (f64::from(incoming.key) * 100.0 - outgoing_key).signum();
        let inside =
            (f64::from(LOWEST_KEY) * 100.0..=f64::from(HIGHEST_KEY) * 100.0).contains(&self.cents);
        if (self.cents - outgoing_key).abs() <= MAX_SHIFT_CENTS {
            self.change = Change::Steady;
            return;
        }
        if asked != incoming.key && ((self.cents - outgoing_key).signum() != toward || !inside) {
            self.change = Change::Steady;
            self.retarget(clock, rate);
            return;
        }
        let base = self.reader.nominal(clock, rate);
        let offset = incoming.nominal(clock, rate) - base;
        let mut reader = incoming;
        reader.base_tau = base;
        reader.base_clock = clock;
        reader.shift = 0.0;
        let search = if harmonics == 0 {
            None
        } else {
            // Shifting the incoming key by a fraction q of its period turns
            // harmonic h of the cross-spectrum by -2 pi h q. Start at q = -1/2.
            let mut search = Search {
                cross: [(0.0, 0.0); HARMONICS],
                turn: [(0.0, 0.0); HARMONICS],
                step: [(0.0, 0.0); HARMONICS],
                harmonics,
                next: 0,
                best: 0,
                best_score: f64::MIN,
                offset,
            };
            #[cfg(test)]
            tests::count_trig();
            let w = 2.0 * std::f64::consts::PI / SHIFTS as f64;
            let first = (w.cos(), -w.sin());
            for h in 0..harmonics {
                search.cross[h] = times(outgoing[h], (incoming_sum[h].0, -incoming_sum[h].1));
                search.turn[h] = if h % 2 == 0 { (-1.0, 0.0) } else { (1.0, 0.0) };
                search.step[h] = if h == 0 {
                    first
                } else {
                    times(search.step[h - 1], first)
                };
            }
            Some(search)
        };
        self.change = Change::Fading {
            outgoing: self.reader,
            at: clock,
            search,
        };
        self.reader = reader;
    }
    /// Try the next `SHIFTS_PER_SAMPLE` shifts; after the last, place the
    /// incoming key. Its shift is wrapped to within half its period, kept
    /// from reading before the start of the syllable, and after "f" or "s"
    /// kept past the end of the noise's overlap fade.
    fn search_step(&mut self, mut search: Search, clock: u64, rate: f64) -> Option<Search> {
        let end = (search.next + SHIFTS_PER_SAMPLE).min(SHIFTS);
        for g in search.next..end {
            let mut score = 0.0;
            for h in 0..search.harmonics {
                score += times(search.cross[h], search.turn[h]).0;
                search.turn[h] = times(search.turn[h], search.step[h]);
            }
            if score > search.best_score {
                search.best_score = score;
                search.best = g;
            }
        }
        search.next = end;
        if end < SHIFTS {
            return Some(search);
        }
        let period = 1.0 / prepared_hz(self.reader.key);
        let offset = search.offset + (search.best as f64 / SHIFTS as f64 - 0.5) * period;
        let nominal = self.reader.nominal(clock, rate);
        let (c, _) = PHONES[class_index(self.class)];
        let floor = if unpitched(c) {
            consonant_duration(c) + OVERLAP
        } else {
            0.0
        };
        #[allow(unused_mut)]
        let mut shift = (offset - (offset / period).round() * period)
            .max(floor - nominal)
            .max(-nominal);
        #[cfg(test)]
        if tests::control() == 1 || tests::control() == 2 {
            shift = 0.0;
        }
        self.reader.shift = shift;
        None
    }
    /// A retune during a fade that asks for the outgoing key again turns the
    /// fade back from where it is; a fade whose incoming key is still silent
    /// is abandoned unheard.
    fn reverse_if_asked(&mut self, clock: u64, rate: f64) {
        let Change::Fading {
            outgoing,
            at,
            search,
        } = self.change
        else {
            return;
        };
        if nearest_key(self.cents) != outgoing.key || outgoing.key == self.reader.key {
            return;
        }
        if search.is_some() {
            self.reader = outgoing;
            self.change = Change::Steady;
            return;
        }
        let fade = CROSSFADE_SECONDS * rate;
        let done = ((clock - at) as f64).min(fade);
        self.change = Change::Fading {
            outgoing: self.reader,
            at: clock.saturating_sub((fade - done).round() as u64),
            search: None,
        };
        self.reader = outgoing;
    }
    /// End a note whose new pitch was refused, as NoteOff would, whatever the
    /// pedal: a release already running, or a legato handover, continues.
    fn end_refused(&mut self, clock: u64) {
        self.held = false;
        if self.off.is_none() {
            self.off = Some(clock);
            self.release = release_of(self.class);
        }
    }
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
fn unit(index: usize, position: f64, pass: Pass) -> f32 {
    let (start, len) = UNITS[index];
    if position < 0.0 || position >= len as f64 - 1.0 {
        return 0.0;
    }
    #[cfg(test)]
    tests::count_unit();
    let i = position.floor() as usize;
    let f = (position - i as f64) as f32;
    let read = |j: usize| {
        let b = (start + j) * 4;
        f32::from_le_bytes(DATA[b..b + 4].try_into().unwrap())
    };
    passed(
        read(i) * (1.0 - f) + read(i + 1) * f,
        read,
        len,
        position,
        pass,
    )
}
fn body(key: i32, vowel: usize, t: f64, pass: Pass) -> f32 {
    let index = (key - LOWEST_KEY) as usize * STRIDE + 7 + vowel;
    let (start, end, cross) = LOOPS[(key - LOWEST_KEY) as usize * 8 + vowel];
    let (start, end, cross) = (start as f64, end as f64, cross as f64);
    let raw = t.max(0.0) * 48000.0;
    let p = if raw < end {
        raw
    } else {
        start + cross + (raw - end) % (end - start - cross)
    };
    if p < end - cross {
        unit(index, p, pass)
    } else {
        // These correlated voice-cycle segments need constant-amplitude fades.
        // Equal-power fades would swell by up to 3 dB at each loop crossing.
        let linear = ((p - (end - cross)) / cross) as f32;
        let f = linear * linear * (3.0 - 2.0 * linear);
        unit(index, p, pass) * (1.0 - f) + unit(index, start + p - (end - cross), pass) * f
    }
}
fn nucleus(key: i32, vowel: usize, consonant: usize, t: f64, pass: Pass) -> f32 {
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
    body(key, vowel, t + offset, pass)
}
/// The release after NoteOff: the "y" glide needs 80 ms, the rest 20 ms.
fn release_of(class: i32) -> f64 {
    if PHONES[class_index(class)].1 == 5 {
        0.080
    } else {
        0.020
    }
}
/// The vowel of note-class `class`, after consonant `c`, from prepared key
/// `key` at bank time `bt` seconds after the consonant; `release_t` is real
/// time since NoteOff.
fn vowel(key: i32, class: i32, c: usize, bt: f64, release_t: Option<f64>, pass: Pass) -> f32 {
    match PHONES[class_index(class)].1 {
        0..=4 => nucleus(key, NUCLEUS[class_index(class)], c, bt, pass),
        5 => {
            let f = release_t.map(|s| (s / 0.055).min(1.0)).unwrap_or(0.0) as f32;
            nucleus(key, 2, c, bt, pass) * (1.0 - f).sqrt()
                + body(key, 3, bt + 0.080, pass) * f.sqrt()
        }
        6 => {
            let f = (bt / 0.065).min(1.0) as f32;
            body(key, 3, bt + 0.080, pass) * (1.0 - f).sqrt()
                + nucleus(key, 4, c, bt, pass) * f.sqrt()
        }
        _ => unreachable!(),
    }
}
/// The syllable of note-class `class` from prepared key `key` at bank time
/// `tau` seconds after NoteOn, as its consonant and its vowel; `release_t` is
/// real time since NoteOff.
fn parts(key: i32, tau: f64, class: i32, release_t: Option<f64>, pass: Pass) -> (f32, f32) {
    let (c, _) = PHONES[class_index(class)];
    let pre = consonant_duration(c);
    let t = tau;
    let mut x = 0.0;
    let mut y = 0.0;
    let overlap = OVERLAP;
    if t < pre + overlap {
        x += consonant(key, c, t, pass)
            * (if t > pre {
                1.0 - (t - pre) / overlap
            } else {
                1.0
            }) as f32;
    }
    if t >= pre {
        let bt = t - pre;
        let value = vowel(key, class, c, bt, release_t, pass);
        y = value * (bt / overlap).min(1.0) as f32;
    }
    (x, y)
}
/// One read of a prepared key: the unit of work the real-time bound counts.
/// A voice makes at most two per rendered sample, and none outside `sample`.
fn read(
    r: &Reader,
    clock: u64,
    rate: f64,
    class: i32,
    release_t: Option<f64>,
    cents: f64,
) -> (f32, f32) {
    #[cfg(test)]
    tests::count_read();
    let pass = Pass::of(r.ratio, cents, rate);
    parts(r.key, r.tau(clock, rate), class, release_t, pass)
}
/// A consonant sung at its recorded length and at the note's pitch, for a
/// note that starts beyond the plain reading, more than 50 cents outside the
/// recorded range (`CONSONANTS_AT_RECORDED_LENGTH`). The vowel starts when the consonant's
/// recorded length has passed in real time, and from then on is read as any
/// vowel is, at the rate the pitch asks.
///
/// Reading the consonant at the note's pitch runs through it faster or
/// slower than real time. Two reads of it, a whole number of the key's
/// periods apart (`slip`), are crossfaded as the read drifts from real time,
/// each handing over to the next: a voiced consonant repeats with the key's
/// period, so the two reads agree and the crossfade passes unheard, while
/// the place read stays within `slip` of real time. Key 60's "r", "m" and
/// "l" repeat every period (0.96 to 0.98 of full agreement, measured on the
/// bank); key 79's repeat better every two (0.60, 0.54 and 0.84) than every
/// one (0.20, -0.03 and 0.82), so above the range the reads lie a whole
/// number of pairs of periods apart. "d" and "t" do not repeat at all. Nothing is kept from
/// sample to sample but the consonant's own reader. The noise of "f" and
/// "s" has no pitch: it is read once, in real time, at its recorded speed.
#[derive(Clone, Copy)]
struct Onset {
    /// The clock at which the vowel starts.
    vowel_at: u64,
    /// The consonant's reader, from NoteOn: its bank time is the time the
    /// consonant would have reached read straight through at the note's pitch.
    pitched: Reader,
    /// The distance between the two reads, in seconds of the recording.
    slip: f64,
    /// How far ahead of real time a read at full level stands (above the
    /// range, so that no read starts before the consonant does).
    lead: f64,
    /// 1 when the note started above the key's pitch, -1 below it.
    way: f64,
}
/// The two reads of a consonant hand over no faster than this, in seconds.
const SHORTEST_HANDOVER: f64 = 0.001;
impl Onset {
    fn new(key: i32, cents: f64, class: i32, clock: u64, rate: f64) -> Self {
        let pre = consonant_duration(PHONES[class_index(class)].0);
        let pitched = Reader::new(key, cents, clock, 0.0);
        let above = pitched.ratio > 1.0;
        let period = if above { 2.0 } else { 1.0 } / prepared_hz(key);
        let drift = (pitched.ratio - 1.0).abs();
        let slip = (SHORTEST_HANDOVER * drift / period).ceil().max(1.0) * period;
        Self {
            vowel_at: clock + (pre * rate).round() as u64,
            pitched,
            slip,
            lead: if above {
                slip * (1.0 - 1.0 / pitched.ratio)
            } else {
                0.0
            },
            way: if above { 1.0 } else { -1.0 },
        }
    }
    /// The consonant at `clock`, for the note of class `class` that started
    /// at clock `at` and now sings `cents`.
    fn consonant(&self, clock: u64, at: u64, rate: f64, class: i32, cents: f64) -> f32 {
        let c = PHONES[class_index(class)].0;
        let pre = consonant_duration(c);
        let t = (clock - at) as f64 / rate;
        if t >= pre + OVERLAP {
            return 0.0;
        }
        let key = self.pitched.key;
        let fade = if t > pre {
            1.0 - (t - pre) / OVERLAP
        } else {
            1.0
        } as f32;
        if unpitched(c) {
            // At its recorded speed nothing of the noise folds back that
            // does not for a note inside the range: no low-pass, at any rate.
            return consonant(key, c, t, PLAIN) * fade;
        }
        let pass = Pass::of(self.pitched.ratio, cents, rate);
        let pitched = self.pitched.nominal(clock, rate);
        let drift = self.way * (pitched - t) - self.lead;
        if drift <= 0.0 {
            return consonant(key, c, pitched, pass) * fade;
        }
        let whole = (drift / self.slip).floor();
        let linear = (drift / self.slip - whole) as f32;
        let f = linear * linear * (3.0 - 2.0 * linear);
        let first = pitched - self.way * whole * self.slip;
        let second = first - self.way * self.slip;
        (consonant(key, c, first, pass) * (1.0 - f) + consonant(key, c, second, pass) * f) * fade
    }
    /// The vowel from reader `r` at `clock`, entering over `OVERLAP` of real time.
    fn vowel(
        &self,
        r: &Reader,
        clock: u64,
        rate: f64,
        class: i32,
        release_t: Option<f64>,
        cents: f64,
    ) -> f32 {
        if clock < self.vowel_at {
            return 0.0;
        }
        let c = PHONES[class_index(class)].0;
        let bt = r.tau(clock, rate) - consonant_duration(c);
        let pass = Pass::of(r.ratio, cents, rate);
        let entered = ((clock - self.vowel_at) as f64 / rate / OVERLAP).min(1.0) as f32;
        vowel(r.key, class, c, bt, release_t, pass) * entered
    }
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
    /// A host note (VST3 NoteOn): a MIDI key and a tuning in cents from that
    /// key's 12-edo pitch at A = 440 Hz. It is sung at the pitch the two
    /// state, 440·2^((key − 69)/12 + tuning/1200) hertz, read from the bank
    /// as `on_pitch` reads that pitch. A pitch outside `LOWEST_HZ` to
    /// `HIGHEST_HZ` is refused and counted in `rejected`, never sung at
    /// another pitch. A key of the recorded range with tuning 0 is read
    /// exactly as recorded. The note-class comes later by `identity`, else
    /// the fallback syllable. The key names the note for `off` when the host
    /// gives no id.
    pub fn on(&mut self, id: i32, key: i32, tuning: f64, velocity: f32) {
        let cents = f64::from(key) * 100.0 + tuning;
        if !reachable(cents) || !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            self.rejected += 1;
            return;
        }
        if velocity == 0.0 {
            self.off(id, key);
            return;
        }
        if self.start(id, key, cents, self.fallback, velocity).is_err() {
            self.rejected += 1;
        }
    }
    /// A note by its pitch in hertz and its note-class (nGen). The id names
    /// the note for `set_pitch` and `off`.
    pub fn on_pitch(&mut self, id: i32, hz: f64, class: i32, velocity: f32) -> Result<(), Refusal> {
        let result = if id < 0
            || !hz.is_finite()
            || hz <= 0.0
            || !valid_class(class)
            || !velocity.is_finite()
            || !(0.0..=1.0).contains(&velocity)
            || velocity == 0.0
        {
            Err(Refusal::Invalid)
        } else if !reachable(cents_of(hz)) {
            Err(Refusal::OutOfRange)
        } else {
            let cents = cents_of(hz);
            self.start(id, nearest_key(cents), cents, class, velocity)
        };
        if result.is_err() {
            self.rejected += 1;
        }
        result
    }
    fn start(
        &mut self,
        id: i32,
        key: i32,
        cents: f64,
        class: i32,
        velocity: f32,
    ) -> Result<(), Refusal> {
        let slot = self
            .voices
            .iter()
            .position(|v| v.used && id >= 0 && v.id == id)
            .or_else(|| self.voices.iter().position(|v| !v.used));
        let Some(i) = slot else {
            return Err(Refusal::NoVoice);
        };
        self.voices[i] = Voice {
            used: true,
            id,
            key,
            cents,
            reader: Reader::new(nearest_key(cents), cents, self.clock, 0.0),
            class,
            velocity,
            at: self.clock,
            ..Voice::default()
        };
        if CONSONANTS_AT_RECORDED_LENGTH && !plainly_read(cents) {
            self.voices[i].sing_consonant_at_recorded_length(self.clock, self.rate);
        }
        Ok(())
    }
    /// A new pitch for a sounding note, from this sample on. It makes no read
    /// of the bank; a key change it starts is spread over later samples. A
    /// pitch that is not finite and positive, or lies outside the reachable
    /// range, is refused and ends the note as NoteOff would: the note is
    /// never sung at a pitch other than the one asked, beyond the release.
    pub fn set_pitch(&mut self, id: i32, hz: f64) -> Result<(), Refusal> {
        let (clock, rate) = (self.clock, self.rate);
        let Some(v) = self
            .voices
            .iter_mut()
            .find(|v| v.used && id >= 0 && v.id == id)
        else {
            self.rejected += 1;
            return Err(Refusal::UnknownNote);
        };
        let result = if !hz.is_finite() || hz <= 0.0 {
            Err(Refusal::Invalid)
        } else if !reachable(cents_of(hz)) {
            Err(Refusal::OutOfRange)
        } else {
            v.cents = cents_of(hz);
            v.reader.retune(v.cents, clock, rate);
            if let Some(onset) = &mut v.onset {
                onset.pitched.retune(v.cents, clock, rate);
            }
            match &mut v.change {
                Change::Steady => {}
                Change::Measuring {
                    incoming,
                    step,
                    harmonics,
                    ..
                } => {
                    incoming.retune(v.cents, clock, rate);
                    *step = phasor_step(hz, rate);
                    *harmonics = (*harmonics).min(usable_harmonics(hz, incoming.key, rate));
                }
                Change::Fading { outgoing, .. } => outgoing.retune(v.cents, clock, rate),
            }
            v.reverse_if_asked(clock, rate);
            v.retarget(clock, rate);
            Ok(())
        };
        if result.is_err() {
            v.end_refused(clock);
            self.rejected += 1;
        }
        result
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
            if v.onset.is_some() {
                // The consonant's length is the new class's.
                v.sing_consonant_at_recorded_length(self.clock, self.rate);
            }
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
                v.release = release_of(v.class);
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
            let class = v.class;
            let (c, _) = PHONES[class_index(class)];
            let pre = consonant_duration(c);
            let release_t = v.off.map(|off| (self.clock - off) as f64 / self.rate);
            let release = v.release_gain(self.clock, self.rate);
            if release <= 0.0 {
                v.used = false;
                continue;
            }
            let (clock, rate) = (self.clock, self.rate);
            let (onset, cents) = (v.onset, v.cents);
            if onset.is_some_and(|o| clock == o.vowel_at) {
                // The vowel starts: a key change the pitch asked for during
                // the consonant begins now.
                v.retarget(clock, rate);
            }
            let (main_c, main_v) = match &onset {
                None => read(&v.reader, clock, rate, class, release_t, cents),
                Some(o) => {
                    #[cfg(test)]
                    tests::count_read();
                    (
                        o.consonant(clock, v.at, rate, class, cents),
                        o.vowel(&v.reader, clock, rate, class, release_t, cents),
                    )
                }
            };
            // The other key of a key change: its whole syllable, or after a
            // consonant sung at its recorded length its vowel alone.
            let other = |r: &Reader| match &onset {
                None => read(r, clock, rate, class, release_t, cents),
                Some(o) => {
                    #[cfg(test)]
                    tests::count_read();
                    (0.0, o.vowel(r, clock, rate, class, release_t, cents))
                }
            };
            let mut x = main_c + main_v;
            match v.change {
                Change::Steady => {}
                Change::Measuring {
                    incoming,
                    until,
                    harmonics,
                    mut outgoing_sum,
                    mut incoming_sum,
                    phasor,
                    step,
                } => {
                    let (ic, iv) = other(&incoming);
                    // A consonant sung at its recorded length is no part of
                    // either key's vowel.
                    let heard = if onset.is_some() { main_v } else { x };
                    let (a, b) = (f64::from(heard), f64::from(ic + iv));
                    let mut p = phasor;
                    for h in 0..harmonics {
                        outgoing_sum[h] =
                            (outgoing_sum[h].0 + a * p.0, outgoing_sum[h].1 + a * p.1);
                        incoming_sum[h] =
                            (incoming_sum[h].0 + b * p.0, incoming_sum[h].1 + b * p.1);
                        #[cfg(test)]
                        tests::count_products(2);
                        p = times(p, phasor);
                    }
                    if clock + 1 >= until {
                        v.finish_measuring(
                            clock + 1,
                            rate,
                            outgoing_sum,
                            incoming_sum,
                            incoming,
                            harmonics,
                        );
                    } else {
                        v.change = Change::Measuring {
                            incoming,
                            until,
                            harmonics,
                            outgoing_sum,
                            incoming_sum,
                            phasor: times(phasor, step),
                            step,
                        };
                    }
                }
                Change::Fading {
                    outgoing,
                    at,
                    search,
                } => {
                    #[allow(unused_mut)]
                    let mut linear = ((clock - at) as f64 / rate / CROSSFADE_SECONDS) as f32;
                    #[cfg(test)]
                    if tests::control() == 2 {
                        linear = 1.0;
                    }
                    if linear >= 1.0 {
                        v.change = Change::Steady;
                        v.retarget(clock, rate);
                    } else {
                        // The two keys are phase-aligned, so a constant-amplitude
                        // fade neither cancels nor swells. Unpitched noise is read
                        // once, from the incoming key: crossfading two copies of
                        // one noise recording read at different places would
                        // sound as a comb filter.
                        // While the shift is chosen the incoming key is silent.
                        let f = if search.is_some() {
                            0.0
                        } else {
                            linear * linear * (3.0 - 2.0 * linear)
                        };
                        let (oc, ov) = other(&outgoing);
                        let consonant = if unpitched(c) || onset.is_some() {
                            main_c
                        } else {
                            main_c * f + oc * (1.0 - f)
                        };
                        x = consonant + main_v * f + ov * (1.0 - f);
                        if let Some(running) = search {
                            let next = v.search_step(running, clock, rate);
                            if let Change::Fading { search, .. } = &mut v.change {
                                *search = next;
                            }
                        }
                    }
                }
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
#[no_mangle]
pub extern "C" fn singer_new(rate: f64) -> *mut Singer {
    if !rate.is_finite() || !(22050.0..=192000.0).contains(&rate) {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(Singer::new(rate)))
}
#[no_mangle]
pub unsafe extern "C" fn singer_free(p: *mut Singer) {
    if !p.is_null() {
        drop(Box::from_raw(p))
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_reset(p: *mut Singer) {
    if let Some(s) = p.as_mut() {
        s.reset()
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_on(p: *mut Singer, id: i32, key: i32, tuning: f64, velocity: f32) {
    if let Some(s) = p.as_mut() {
        s.on(id, key, tuning, velocity)
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_off(p: *mut Singer, id: i32, key: i32) {
    if let Some(s) = p.as_mut() {
        s.off(id, key)
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_identity(p: *mut Singer, id: i32, value: f64) {
    if let Some(s) = p.as_mut() {
        s.identity(id, value)
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_sustain(p: *mut Singer, value: bool) {
    if let Some(s) = p.as_mut() {
        s.sustain(value)
    }
}
#[no_mangle]
pub unsafe extern "C" fn singer_fallback(p: *mut Singer, g: i32) {
    if let Some(s) = p.as_mut() {
        if valid_class(g) {
            s.fallback = g
        }
    }
}
/// The lowest note class the singer sings (`MIN_NGEN`, written by `build.rs`
/// from the Kernel); the plug-in maps its note-class parameter from it.
#[no_mangle]
pub extern "C" fn singer_class_min() -> i32 {
    MIN_NGEN
}
/// The number of steps from the lowest to the highest note class
/// (`MAX_NGEN - MIN_NGEN`).
#[no_mangle]
pub extern "C" fn singer_class_span() -> i32 {
    MAX_NGEN - MIN_NGEN
}
/// The class the singer sings when the score names none.
#[no_mangle]
pub extern "C" fn singer_default_class() -> i32 {
    DEFAULT_FALLBACK_CLASS
}
/// `singer_on_pitch` and `singer_pitch` return 0 when the note is sung, a
/// `Refusal` code (1 outside the reachable range, 2 invalid argument, 3 no
/// free voice, 4 no sounding note with this id) otherwise, and -1 for a null
/// singer.
fn status(result: Result<(), Refusal>) -> i32 {
    result.map(|()| 0).unwrap_or_else(|r| r as i32)
}
/// Start note `id` (0 or more) at `hz` hertz with note-class `class` (nGen,
/// `singer_class_min()` to `singer_class_min() + singer_class_span()`) and
/// velocity in (0, 1].
///
/// # Safety
/// `p` is null or a singer from `singer_new` not yet freed.
#[no_mangle]
pub unsafe extern "C" fn singer_on_pitch(
    p: *mut Singer,
    id: i32,
    hz: f64,
    class: i32,
    velocity: f32,
) -> i32 {
    p.as_mut()
        .map(|s| status(s.on_pitch(id, hz, class, velocity)))
        .unwrap_or(-1)
}
/// Sing sounding note `id` at `hz` hertz from the next sample on. An
/// unreachable pitch releases the note and returns 1.
///
/// # Safety
/// `p` is null or a singer from `singer_new` not yet freed.
#[no_mangle]
pub unsafe extern "C" fn singer_pitch(p: *mut Singer, id: i32, hz: f64) -> i32 {
    p.as_mut()
        .map(|s| status(s.set_pitch(id, hz)))
        .unwrap_or(-1)
}
/// The lowest pitch sung, in hertz (`LOWEST_HZ`).
#[no_mangle]
pub extern "C" fn singer_lowest_hz() -> f64 {
    LOWEST_HZ
}
/// The highest pitch sung, in hertz (`HIGHEST_HZ`).
#[no_mangle]
pub extern "C" fn singer_highest_hz() -> f64 {
    HIGHEST_HZ
}
#[no_mangle]
pub unsafe extern "C" fn singer_next(p: *mut Singer) -> f32 {
    p.as_mut().map(|s| s.sample()).unwrap_or(0.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    thread_local! {
        static READS: Cell<u64> = const { Cell::new(0) };
    }
    /// Counts each read of a prepared key's syllable (one `syllable` call).
    pub(super) fn count_read() {
        READS.with(|c| c.set(c.get() + 1));
    }
    fn reads() -> u64 {
        READS.with(|c| c.get())
    }
    thread_local! {
        static UNIT_READS: Cell<u64> = const { Cell::new(0) };
        static TAPS: Cell<u64> = const { Cell::new(0) };
    }
    /// Counts each read of one unit of the bank.
    pub(super) fn count_unit() {
        UNIT_READS.with(|c| c.set(c.get() + 1));
    }
    /// Counts the bank samples the low-pass reads, and keeps the most that
    /// one read of a unit took.
    pub(super) fn count_taps(n: u64) {
        TAPS.with(|c| c.set(c.get() + n));
        MOST_TAPS.with(|c| c.set(c.get().max(n)));
    }
    thread_local! {
        static MOST_TAPS: Cell<u64> = const { Cell::new(0) };
    }
    /// The most bank samples one low-passed read of a unit has taken since
    /// the last call, which starts the count afresh.
    fn most_taps_of_one_read() -> u64 {
        MOST_TAPS.with(|c| c.replace(0))
    }
    fn units_and_taps() -> (u64, u64) {
        (UNIT_READS.with(|c| c.get()), TAPS.with(|c| c.get()))
    }
    thread_local! {
        static PRODUCTS: Cell<u64> = const { Cell::new(0) };
        static TRIG: Cell<u64> = const { Cell::new(0) };
        static CONTROL: Cell<u8> = const { Cell::new(0) };
    }
    /// Counts complex products of the key-change arithmetic.
    pub(super) fn count_products(n: u64) {
        PRODUCTS.with(|c| c.set(c.get() + n));
    }
    /// Counts sine-cosine pairs of the key-change arithmetic.
    pub(super) fn count_trig() {
        TRIG.with(|c| c.set(c.get() + 1));
    }
    fn ops() -> (u64, u64) {
        (PRODUCTS.with(|c| c.get()), TRIG.with(|c| c.get()))
    }
    /// A negative control for the crossing tests: 1 forces the alignment
    /// shift to zero; 2 also replaces the crossfade by a hard switch.
    pub(super) fn control() -> u8 {
        CONTROL.with(|c| c.get())
    }
    fn set_control(v: u8) {
        CONTROL.with(|c| c.set(v));
    }
    fn hz(cents: f64) -> f64 {
        440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
    }
    fn prepared_hz(key: i32) -> f64 {
        440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0)
    }
    /// Every reader of a voice that is being read: the main one and, during a
    /// key change, the other.
    fn readers(v: &Voice) -> Vec<Reader> {
        let mut r = vec![v.reader];
        r.extend(other_reader(v));
        r
    }
    fn other_reader(v: &Voice) -> Option<Reader> {
        match v.change {
            Change::Steady => None,
            Change::Measuring { incoming, .. } => Some(incoming),
            Change::Fading { outgoing, .. } => Some(outgoing),
        }
    }
    /// The clock at which the current crossfade began.
    fn fade_start(v: &Voice) -> Option<u64> {
        match v.change {
            Change::Fading { at, .. } => Some(at),
            _ => None,
        }
    }
    /// Cents between a reader's sung pitch and its key's prepared pitch.
    fn deviation(r: &Reader) -> f64 {
        1200.0 * r.ratio.log2()
    }
    fn assert_honoured(v: &Voice, asked: f64, what: &str) {
        for r in readers(v) {
            let sung = prepared_hz(r.key) * r.ratio;
            assert!(
                (sung / asked - 1.0).abs() < 1e-9,
                "{what}: key {} sings {sung}, asked {asked}",
                r.key
            );
        }
    }
    fn render(s: &mut Singer, seconds: f64) -> Vec<f32> {
        (0..(seconds * s.rate) as usize)
            .map(|_| s.sample())
            .collect()
    }
    /// The samples one key change lasts when it starts at `hz`: its
    /// measurement, by the code's own rule, plus the crossfade.
    fn change_samples(hz: f64, rate: f64) -> usize {
        measure_samples(hz, rate) as usize + (CROSSFADE_SECONDS * rate).ceil() as usize + 1
    }
    #[test]
    fn work_per_sample_is_bounded_with_32_voices_crossing_at_once() {
        // Item 1: at most two syllable reads per sounding voice per rendered
        // sample, counting the retune calls made before that sample, at every
        // rate, with all 32 voices crossing a key in the same sample.
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let mut s = Singer::new(rate);
            for i in 0..32 {
                let key = 60 + i % 19;
                s.on_pitch(
                    i,
                    hz(f64::from(key) * 100.0),
                    [-2, 0, 2, -3, -1, 1, 3, 9][i as usize % 8],
                    0.7,
                )
                .unwrap();
            }
            render(&mut s, 0.1);
            let mut worst = 0;
            for n in 0..(0.3 * rate) as usize {
                let before = reads();
                for i in 0..32 {
                    let key = 60 + i % 19;
                    // Every voice jumps 60 cents up in one sample, then all
                    // glide another 48 cents together.
                    let bend = if n == 0 {
                        60.0
                    } else {
                        60.0 + 48.0 * (n as f64 / (0.3 * rate))
                    };
                    s.set_pitch(i, hz(f64::from(key) * 100.0 + bend)).unwrap();
                }
                let sounding = s.voices.iter().filter(|v| v.used).count() as u64;
                s.sample();
                let work = reads() - before;
                assert!(
                    work <= 2 * sounding,
                    "rate={rate} sample={n}: {work} reads for {sounding} voices"
                );
                worst = worst.max(work);
            }
            assert!(worst <= 64, "rate={rate}: {worst}");
            eprintln!("WORK rate={rate} most reads in one sample: {worst}");
        }
    }
    #[test]
    fn a_jump_goes_straight_to_the_nearest_key() {
        // Item 3: 400 cents up in one call, one key change, straight to key 68.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), 0, 0.7).unwrap();
        render(&mut s, 0.3);
        s.set_pitch(1, hz(6800.0)).unwrap();
        let mut keys = Vec::new();
        let mut far = 0;
        for _ in 0..(0.2 * 48000.0) as usize {
            for r in readers(&s.voices[0]) {
                if !keys.contains(&r.key) {
                    keys.push(r.key);
                }
            }
            far += readers(&s.voices[0])
                .iter()
                .any(|r| deviation(r).abs() > MAX_SHIFT_CENTS + 1e-9) as usize;
            s.sample();
        }
        keys.sort();
        assert_eq!(keys, [64, 68]);
        assert!(
            far <= change_samples(hz(6800.0), 48000.0),
            "a key read far for {far} samples"
        );
        assert_eq!(readers(&s.voices[0]).len(), 1);
        assert_eq!(s.voices[0].reader.key, 68);
    }
    #[test]
    fn an_octave_glide_in_100_ms_keeps_the_stated_bound() {
        // Item 3: no reader lies further from its prepared pitch than 50 cents
        // plus the distance the pitch moved in the last two key changes; once
        // the pitch holds, within two key changes only its nearest key sounds.
        let mut s = Singer::new(48000.0);
        let (from, to) = (6050.0, 7250.0);
        s.on_pitch(1, hz(from), 1, 0.7).unwrap();
        render(&mut s, 0.2);
        let glide = 4800;
        // Two key changes at the glide's lowest pitch: the longest they last.
        let window = 2 * change_samples(hz(from), 48000.0);
        // Once the pitch rests: two key changes near the top of the glide.
        let settle = 2 * change_samples(hz(to - 200.0), 48000.0);
        let mut asked = Vec::new();
        for n in 0..glide + settle + 4800 {
            let c = from + (to - from) * (n as f64 / glide as f64).min(1.0);
            asked.push(c);
            s.set_pitch(1, hz(c)).unwrap();
            let moved = (c - asked[n.saturating_sub(window)]).abs();
            for r in readers(&s.voices[0]) {
                assert!(
                    deviation(&r).abs() <= CROSSOVER_CENTS + moved + 1e-6,
                    "n={n}: key {} at {:.1} cents",
                    r.key,
                    deviation(&r)
                );
            }
            if n >= glide + settle {
                assert_eq!(readers(&s.voices[0]).len(), 1, "n={n}: still changing key");
                assert!(deviation(&s.voices[0].reader).abs() <= CROSSOVER_CENTS + 1e-6);
            }
            s.sample();
        }
    }
    #[test]
    fn a_reversal_inside_the_band_changes_no_key() {
        // Item 3: past the band by 1 cent and straight back changes nothing;
        // a vibrato across the crossover inside the band changes nothing.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), 0, 0.7).unwrap();
        render(&mut s, 0.3);
        s.set_pitch(1, hz(6456.0)).unwrap();
        s.sample();
        s.set_pitch(1, hz(6452.0)).unwrap();
        for n in 0..4800 {
            let c = 6452.0 + 6.0 * (n as f64 / 400.0).sin() - 3.0;
            s.set_pitch(1, hz(c)).unwrap();
            // The incoming key may be read, unheard, while the change is
            // measured; the change is cancelled and no key fades in.
            assert_eq!(s.voices[0].reader.key, 64, "n={n}");
            assert_eq!(fade_start(&s.voices[0]), None, "n={n}");
            s.sample();
        }
    }
    /// The largest step between neighbouring samples from `a` for `n` samples.
    fn step_at(x: &[f32], a: usize, n: usize) -> f32 {
        largest_step(x, a, (a + n).min(x.len()))
    }
    #[test]
    fn refused_retune_never_shortens_a_running_release() {
        // Item 4: a "y" syllable releases over 80 ms; a refused retune 10 ms
        // into it lets it finish, with no step.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6600.0), 9, 0.7).unwrap();
        let mut x = render(&mut s, 0.3);
        s.off(1, 0);
        x.extend(render(&mut s, 0.010));
        let at = x.len();
        assert_eq!(s.set_pitch(1, 5000.0), Err(Refusal::OutOfRange));
        x.extend(render(&mut s, 0.040));
        assert!(s.voices[0].used, "release cut short");
        assert!(
            step_at(&x, at - 2, 4) <= step_at(&x, at - 480, 478).max(step_at(&x, at + 2, 478)),
            "step at the refusal"
        );
    }
    #[test]
    fn refused_retune_lets_a_handover_finish() {
        // Item 4: the outgoing note of a legato join keeps its handover curve.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6000.0), -2, 0.6).unwrap();
        let mut x = render(&mut s, 0.594);
        s.off(1, 0);
        x.extend(render(&mut s, 0.006));
        s.on_pitch(2, hz(6200.0), 0, 0.6).unwrap();
        x.extend(render(&mut s, 0.010));
        let handover = s.voices[0].handover;
        assert!(handover.is_some(), "fixture must be a legato join");
        let at = x.len();
        assert_eq!(s.set_pitch(1, 5000.0), Err(Refusal::OutOfRange));
        x.extend(render(&mut s, 0.010));
        assert_eq!(
            s.voices[0].handover.map(|h| h.0),
            handover.map(|h| h.0),
            "handover replaced"
        );
        assert!(
            step_at(&x, at - 2, 4) <= step_at(&x, at - 480, 478).max(step_at(&x, at + 2, 478)),
            "step at the refusal"
        );
    }
    #[test]
    fn every_refused_retune_releases_the_note() {
        // Item 5: a pitch that is not finite or not positive ends the note too.
        for bad in [f64::NAN, f64::INFINITY, 0.0, -440.0, 5000.0] {
            let mut s = Singer::new(48000.0);
            s.on_pitch(1, hz(6600.0), 2, 0.7).unwrap();
            render(&mut s, 0.3);
            assert!(s.set_pitch(1, bad).is_err());
            assert!(s.voices[0].off.is_some(), "{bad}: still sounding");
            render(&mut s, 0.060);
            assert!(!s.voices[0].used, "{bad}: not released");
        }
    }
    #[test]
    fn crossing_shifts_never_accumulate() {
        // Item 6: twenty crossings each way; the bank time read never lies more
        // than half a period of its key from the unshifted bank time.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), 1, 0.7).unwrap();
        let mut nominal = 0.0;
        for n in 0..(4.0 * 48000.0) as usize {
            let c = 6400.0
                + 54.0
                + 20.0 * (n as f64 / 48000.0 * 2.0 * std::f64::consts::PI * 5.0).sin();
            s.set_pitch(1, hz(c)).unwrap();
            let r = s.voices[0].reader;
            let half = 0.5 / prepared_hz(r.key);
            let tau = r.tau(s.clock, s.rate);
            assert!(
                (tau - nominal).abs() <= half + 1e-9,
                "n={n}: bank time {tau} against {nominal}"
            );
            assert!(tau >= 0.0);
            nominal += r.ratio / s.rate;
            s.sample();
        }
    }
    #[test]
    fn an_early_crossing_never_reads_before_the_unit() {
        // Item 6: a crossing in the first millisecond keeps bank time >= 0.
        for g in [-2, 0, 2, 1] {
            let mut s = Singer::new(48000.0);
            s.on_pitch(1, hz(6400.0), g, 0.7).unwrap();
            let mut x = Vec::new();
            for n in 0..4800 {
                s.set_pitch(1, hz(6400.0 + if n >= 20 { 70.0 } else { 0.0 }))
                    .unwrap();
                for r in readers(&s.voices[0]) {
                    assert!(r.tau(s.clock, s.rate) >= 0.0, "g={g} n={n}");
                }
                x.push(s.sample());
            }
            assert!(
                x[20..200].iter().any(|v| v.abs() > 1e-4),
                "g={g}: silent after the crossing"
            );
        }
    }
    #[test]
    fn an_unpitched_consonant_crossing_reads_the_noise_once() {
        // Item 6: during "s" (So) and "f" (Fa) the noise is one recording for
        // every key; the key changes with the noise read from the same place.
        for g in [-1, -3] {
            let mut s = Singer::new(48000.0);
            s.on_pitch(1, hz(6400.0), g, 0.7).unwrap();
            let mut x = render(&mut s, 0.020);
            let before = s.voices[0].reader.tau(s.clock, s.rate);
            s.set_pitch(1, hz(6460.0)).unwrap();
            let r = s.voices[0].reader;
            assert_eq!(r.key, 65, "g={g}: the key changes at once");
            assert_eq!(
                r.tau(s.clock, s.rate),
                before,
                "g={g}: noise read from another place"
            );
            let at = x.len();
            x.extend(render(&mut s, 0.040));
            assert!(
                step_at(&x, at - 2, 4) <= step_at(&x, at - 480, 478).max(step_at(&x, at + 2, 478))
            );
        }
    }
    #[test]
    fn retunes_are_honoured_in_every_part_of_a_note() {
        // Item 7: during the consonant, a crossfade, the release and a
        // legato handover, the new pitch is sung by every key being read.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), -2, 0.7).unwrap();
        render(&mut s, 0.010);
        s.set_pitch(1, hz(6431.0)).unwrap();
        assert_honoured(&s.voices[0], hz(6431.0), "consonant");
        render(&mut s, 0.3);
        s.set_pitch(1, hz(6470.0)).unwrap();
        for k in 0..400 {
            let c = 6470.0 + k as f64 * 0.05;
            s.set_pitch(1, hz(c)).unwrap();
            assert_honoured(&s.voices[0], hz(c), "key change");
            s.sample();
        }
        render(&mut s, 0.1);
        s.off(1, 0);
        render(&mut s, 0.004);
        assert_eq!(s.set_pitch(1, hz(6420.0)), Ok(()));
        assert_honoured(&s.voices[0], hz(6420.0), "release");
        // A legato handover: the outgoing voice can still be retuned.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6000.0), -2, 0.6).unwrap();
        render(&mut s, 0.594);
        s.off(1, 0);
        render(&mut s, 0.006);
        s.on_pitch(2, hz(6200.0), 0, 0.6).unwrap();
        render(&mut s, 0.005);
        assert!(s.voices[0].handover.is_some());
        assert_eq!(s.set_pitch(1, hz(6010.0)), Ok(()));
        assert_honoured(&s.voices[0], hz(6010.0), "handover");
    }
    #[test]
    fn a_held_note_crosses_the_banks_edges_without_a_step() {
        // Down from key 61 to 1000 cents below the bank and back, then up
        // from key 78 to 600 cents above it and back. Outside the bank the
        // edge key is read at the asked rate: no key change at the edge.
        for (from, to, keys) in [
            (6100.0, 5000.0, [61, 60, 61]),
            (7800.0, 8400.0, [78, 79, 78]),
        ] {
            let mut s = Singer::new(48000.0);
            s.on_pitch(1, hz(from), 1, 0.7).unwrap();
            let mut x = render(&mut s, 0.3);
            let mut seen = vec![s.voices[0].reader.key];
            let mut edges = Vec::new();
            let mut fades = Vec::new();
            let n = 96000;
            let mut last = from;
            for i in 0..n {
                let f = i as f64 / n as f64;
                let c = from + (to - from) * (1.0 - (2.0 * f - 1.0).abs());
                s.set_pitch(1, hz(c)).unwrap();
                let edge = if to < from {
                    6000.0 - MAX_SHIFT_CENTS
                } else {
                    7900.0 + MAX_SHIFT_CENTS
                };
                if (last - edge).signum() != (c - edge).signum() {
                    edges.push(x.len());
                }
                last = c;
                if fade_start(&s.voices[0]) == Some(s.clock) {
                    fades.push(x.len());
                }
                if *seen.last().unwrap() != s.voices[0].reader.key {
                    seen.push(s.voices[0].reader.key);
                }
                if !(6000.0..=7900.0).contains(&c) {
                    // Outside the bank no key but the edge key is heard or fades
                    // in. A key change begun inside may still be ending: its
                    // outgoing key is heard only while the edge key is the one
                    // coming in.
                    let edge = if c < 6000.0 { 60 } else { 79 };
                    let v = &s.voices[0];
                    let heard = match v.change {
                        Change::Measuring { incoming, .. } => {
                            v.reader.key == edge || incoming.key == edge
                        }
                        _ => v.reader.key == edge,
                    };
                    assert!(heard, "c={c}: key {} heard outside the bank", v.reader.key);
                }
                x.push(s.sample());
            }
            x.extend(render(&mut s, 0.2));
            assert_eq!(seen, keys);
            assert_eq!(edges.len(), 2);
            for at in edges.iter().chain(&fades) {
                let inside = largest_step(&x, at - 1, at + 960);
                let around =
                    largest_step(&x, at - 4800, at - 1).max(largest_step(&x, at + 960, at + 5760));
                assert!(inside <= 1.05 * around, "from {from}: step at {at}");
            }
        }
    }
    /// The keys heard (main, and outgoing while fading) at each sample.
    fn heard_keys(s: &mut Singer, seconds: f64, asked: f64) -> Vec<i32> {
        let mut keys = Vec::new();
        for _ in 0..(seconds * s.rate) as usize {
            s.set_pitch(1, asked).unwrap();
            let v = &s.voices[0];
            let mut now = vec![v.reader.key];
            if let Change::Fading { outgoing, .. } = v.change {
                now.push(outgoing.key);
            }
            for k in now {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
            s.sample();
        }
        keys
    }
    #[test]
    fn a_stale_change_below_the_bank_is_never_heard() {
        // Item 2: on key 60 the pitch rises 56 cents, a change toward key 61 is
        // measured, then the pitch drops 1,000 cents below the bank before the
        // measurement ends. Key 61 is never heard; only key 60 is.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6000.0), 1, 0.7).unwrap();
        render(&mut s, 0.3);
        s.set_pitch(1, hz(6056.0)).unwrap();
        assert!(
            matches!(s.voices[0].change, Change::Measuring { incoming, .. } if incoming.key == 61)
        );
        s.sample();
        assert_eq!(heard_keys(&mut s, 0.3, hz(5000.0)), [60]);
    }
    #[test]
    fn a_stale_change_inside_the_bank_goes_to_the_right_key() {
        // Item 2: on key 64 the pitch rises 56 cents (toward key 65), then
        // falls to 6330 cents before the measurement ends: key 65 is never
        // heard, and the change goes to key 63.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), 1, 0.7).unwrap();
        render(&mut s, 0.3);
        s.set_pitch(1, hz(6456.0)).unwrap();
        s.sample();
        let mut keys = heard_keys(&mut s, 0.3, hz(6330.0));
        keys.sort();
        assert_eq!(keys, [63, 64]);
        assert_eq!(s.voices[0].reader.key, 63);
    }
    #[test]
    fn a_reversal_during_the_fade_fades_back() {
        // Item 2: the fade toward key 61 has begun when the pitch drops below
        // the bank; the fade turns back toward key 60 from where it is.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6000.0), 1, 0.7).unwrap();
        render(&mut s, 0.3);
        let mut x = render(&mut s, 0.1);
        s.set_pitch(1, hz(6060.0)).unwrap();
        while fade_start(&s.voices[0]).is_none() {
            x.push(s.sample());
        }
        for _ in 0..240 {
            x.push(s.sample());
        }
        let at = x.len();
        s.set_pitch(1, hz(5000.0)).unwrap();
        assert_eq!(s.voices[0].reader.key, 60, "the fade turns back to key 60");
        x.extend(render(&mut s, 0.1));
        assert_eq!(readers(&s.voices[0]).len(), 1);
        assert_eq!(s.voices[0].reader.key, 60);
        assert!(
            step_at(&x, at - 2, 4)
                <= 1.05 * step_at(&x, at - 2000, 1998).max(step_at(&x, at + 2, 1998))
        );
    }
    #[test]
    fn work_at_the_end_of_32_measurements_is_bounded() {
        // Item 6: 32 voices at one pitch end their measurements in the same
        // sample. The arithmetic of the phase measurement and the shift choice
        // per voice per sample, counting retune calls before the sample, stays
        // within OPS_PER_SAMPLE complex products and TRIG_PER_SAMPLE trig pairs.
        for rate in [22050.0, 48000.0, 192000.0] {
            let mut s = Singer::new(rate);
            for i in 0..32 {
                s.on_pitch(i, hz(6400.0), [-2, 0, 2, 1][i as usize % 4], 0.7)
                    .unwrap();
            }
            render(&mut s, 0.3);
            let (mut worst_ops, mut worst_trig) = (0, 0);
            for n in 0..(0.1 * rate) as usize {
                let before = ops();
                for i in 0..32 {
                    s.set_pitch(i, hz(6460.0 + n as f64 * 1e-4)).unwrap();
                }
                let sounding = s.voices.iter().filter(|v| v.used).count() as u64;
                s.sample();
                let (products, trig) = (ops().0 - before.0, ops().1 - before.1);
                assert!(
                    products <= OPS_PER_SAMPLE * sounding,
                    "rate={rate} n={n}: {products}"
                );
                assert!(
                    trig <= TRIG_PER_SAMPLE * sounding,
                    "rate={rate} n={n}: {trig}"
                );
                worst_ops = worst_ops.max(products);
                worst_trig = worst_trig.max(trig);
            }
            eprintln!(
                "OPS rate={rate} most in one sample: {worst_ops} products, {worst_trig} trig pairs"
            );
        }
    }
    #[test]
    fn alignment_uses_only_harmonics_below_half_the_rate() {
        // Item 7.
        assert_eq!(usable_harmonics(2637.0, 61, 22050.0), 4);
        assert_eq!(usable_harmonics(2637.0, 79, 48000.0), 8);
        assert_eq!(usable_harmonics(440.0, 69, 22050.0), 8);
        assert_eq!(usable_harmonics(12000.0, 79, 22050.0), 0);
        // A jump from 440 Hz to 2637 Hz at 22,050 Hz changes key and stays finite.
        let mut s = Singer::new(22050.0);
        s.on_pitch(1, 440.0, 1, 0.7).unwrap();
        render(&mut s, 0.3);
        s.set_pitch(1, 2637.0).unwrap();
        let x = render(&mut s, 0.3);
        assert!(x.iter().all(|v| v.is_finite()));
        assert_eq!(s.voices[0].reader.key, 79);
    }
    #[test]
    fn a_change_after_the_noise_never_reaches_back_into_it() {
        // Item 8: changes measured just after "s" and "f" place the incoming
        // key no earlier than the end of the noise's overlap fade.
        for g in [-1, -3] {
            let (c, _) = PHONES[class_index(g)];
            let end = consonant_duration(c) + OVERLAP;
            for k in 0..24 {
                let mut s = Singer::new(48000.0);
                s.on_pitch(1, hz(6400.0), g, 0.7).unwrap();
                while s.voices[0].reader.tau(s.clock, s.rate) < end + k as f64 * 0.0001 {
                    s.sample();
                }
                s.set_pitch(1, hz(6460.0)).unwrap();
                for _ in 0..4800 {
                    if fade_start(&s.voices[0]).is_some() {
                        let tau = s.voices[0].reader.tau(s.clock, s.rate);
                        assert!(
                            tau >= end,
                            "g={g} k={k}: incoming read at {tau} inside the noise"
                        );
                    }
                    s.sample();
                }
            }
        }
    }
    #[test]
    fn a_reused_note_id_names_the_new_note() {
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(6400.0), 0, 0.7).unwrap();
        render(&mut s, 0.1);
        s.on_pitch(1, hz(7000.0), 1, 0.7).unwrap();
        assert_eq!(s.voices.iter().filter(|v| v.used).count(), 1);
        s.set_pitch(1, hz(7010.0)).unwrap();
        assert_eq!(s.voices[0].class, 1);
        assert_honoured(&s.voices[0], hz(7010.0), "reused id");
    }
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
                    .map(|i| nucleus(key, 3, c, i as f64 / 48000.0, PLAIN))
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
                    assert_eq!(nucleus(key, vowel, c, t, PLAIN), body(key, vowel, t, PLAIN));
                }
            }
        }
    }
    /// The largest step between neighbouring samples in `x[a..b]`.
    fn largest_step(x: &[f32], a: usize, b: usize) -> f32 {
        x[a..b]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }
    /// The level at each key crossing of a held note glided 108 cents up and
    /// back, against the level around it, and the largest step there against
    /// the largest in the 100 ms around it; one syllable per vowel family.
    fn crossings() -> Vec<(i32, f32, f32)> {
        let mut out = Vec::new();
        for g in [-2, 0, 2, -3, -16, 9, 16] {
            let mut s = Singer::new(48000.0);
            let base = 6400.0;
            s.on_pitch(1, hz(base), g, 0.7).unwrap();
            let mut x = Vec::new();
            let mut fades = Vec::new();
            for i in 0..57600 {
                let up = (i as f64 - 9600.0).clamp(0.0, 19200.0) / 19200.0;
                let down = (i as f64 - 33600.0).clamp(0.0, 19200.0) / 19200.0;
                s.set_pitch(1, hz(base + 108.0 * (up - down))).unwrap();
                if fade_start(&s.voices[0]) == Some(s.clock) {
                    fades.push((i, s.voices[0].reader.key));
                }
                x.push(s.sample());
            }
            // One crossover each way: to key 65 above +55 cents, back below.
            assert_eq!(
                fades.iter().map(|f| f.1).collect::<Vec<_>>(),
                [65, 64],
                "g={g}"
            );
            assert_eq!(s.voices[0].reader.key, 64);
            let fade = (CROSSFADE_SECONDS * 48000.0) as usize;
            let rms = |a: usize, b: usize| {
                (x[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt()
            };
            for (at, _) in fades {
                // From the last sample before the fade: the step into it.
                let inside = largest_step(&x, at - 1, at + fade);
                let around = largest_step(&x, at - 5 * fade, at - 1).max(largest_step(
                    &x,
                    at + fade,
                    at + 6 * fade,
                ));
                let level =
                    rms(at, at + fade) / rms(at - 2 * fade, at).max(rms(at + fade, at + 3 * fade));
                out.push((g, level, inside / around));
            }
        }
        out
    }
    /// The aligned crossings measure 0.942 to 1.007; the band allows 0.01
    /// either side.
    const LEVEL_BAND: std::ops::RangeInclusive<f32> = 0.93..=1.02;
    #[test]
    fn crossings_are_aligned_in_level() {
        // Item 5: every aligned crossing lies in the band, and the same
        // crossings with the alignment shift forced to zero do not.
        for (g, level, step) in crossings() {
            eprintln!("LEVEL g={g} level={level:.3} step={step:.3}");
            assert!(LEVEL_BAND.contains(&level), "g={g}: level {level}");
        }
        set_control(1);
        let unaligned = crossings();
        set_control(0);
        let worst = unaligned.iter().map(|c| c.1).fold(f32::MAX, f32::min);
        eprintln!("UNALIGNED lowest level {worst:.3}");
        assert!(
            unaligned.iter().any(|c| !LEVEL_BAND.contains(&c.1)),
            "the level test cannot tell"
        );
    }
    #[test]
    fn crossings_have_no_hard_switch() {
        // The step test guards against a hard switch between keys: the
        // largest step from the last sample before a crossing's fade through
        // the fade stays within 5 percent of the largest in the 100 ms around
        // it (that step varies by up to 18 percent between neighbouring 20 ms
        // windows of a held note with no crossing at all). Its negative
        // control, an unaligned hard switch, measures up to 11 times the steps
        // around it. Alignment itself is what the level test checks.
        for (g, _, step) in crossings() {
            assert!(step <= 1.05, "g={g}: step {step}");
        }
        set_control(2);
        let hard = crossings();
        set_control(0);
        let worst = hard.iter().map(|c| c.2).fold(0.0, f32::max);
        eprintln!("HARD SWITCH largest step ratio {worst:.3}");
        assert!(hard.iter().any(|c| c.2 > 1.05), "the step test cannot tell");
    }
    #[test]
    fn c_interface_reports_each_outcome() {
        unsafe {
            let p = singer_new(48000.0);
            assert_eq!(singer_on_pitch(p, 1, 440.0, 1, 0.7), 0);
            assert_eq!(singer_pitch(p, 1, 466.16), 0);
            assert_eq!(singer_pitch(p, 1, 5000.0), Refusal::OutOfRange as i32);
            assert_eq!(singer_on_pitch(p, 2, 440.0, 99, 0.7), 2);
            assert_eq!(singer_pitch(p, 7, 440.0), 4);
            assert_eq!(singer_on_pitch(std::ptr::null_mut(), 1, 440.0, 1, 0.7), -1);
            assert_eq!(singer_pitch(std::ptr::null_mut(), 1, 440.0), -1);
            assert_eq!(
                (singer_lowest_hz(), singer_highest_hz()),
                (LOWEST_HZ, HIGHEST_HZ)
            );
            singer_free(p);
        }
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
    #[test]
    fn work_outside_the_recorded_range_is_bounded() {
        // Outside the recorded range a voice still makes at most two
        // syllable reads per rendered sample, which read at most
        // `UNIT_READS_PER_SAMPLE` units of the bank; above it the low-pass
        // takes at most `low_pass_taps` bank samples for each. All 32 voices
        // start at the highest pitch, on the syllables that read the most
        // units ("y" and "w" blend two vowels), and jump into the bank and
        // back while their consonants and vowels sound.
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut s = Singer::new(rate);
            let top = HIGHEST_HZ * 0.9999;
            for i in 0..32 {
                s.on_pitch(i, top, [9, 16, 2, -1][i as usize % 4], 0.7)
                    .unwrap();
            }
            let (mut most_units, mut most_taps) = (0, 0);
            for n in 0..(0.5 * rate) as usize {
                let (reads_before, (units_before, taps_before)) = (reads(), units_and_taps());
                let t = n as f64 / rate;
                if (t / 0.07) as usize % 2 == 1 {
                    for i in 0..32 {
                        let _ = s.set_pitch(i, hz(7050.0));
                    }
                } else {
                    for i in 0..32 {
                        let _ = s.set_pitch(i, top);
                    }
                }
                if n == (0.3 * rate) as usize {
                    for i in 0..32 {
                        s.off(i, 0);
                    }
                }
                let sounding = s.voices.iter().filter(|v| v.used).count() as u64;
                s.sample();
                let (units, taps) = units_and_taps();
                let (units, taps) = (units - units_before, taps - taps_before);
                assert!(reads() - reads_before <= 2 * sounding, "rate={rate} n={n}");
                assert!(
                    units <= UNIT_READS_PER_SAMPLE * sounding,
                    "rate={rate} n={n}: {units} unit reads for {sounding} voices"
                );
                assert!(
                    taps <= UNIT_READS_PER_SAMPLE * low_pass_taps(rate) as u64 * sounding,
                    "rate={rate} n={n}: {taps} bank samples for {sounding} voices"
                );
                most_units = most_units.max(units);
                most_taps = most_taps.max(taps);
            }
            assert!(most_taps > 0, "the low-pass never ran");
            eprintln!(
                "WORK rate={rate}: most unit reads in one sample {most_units}, most low-pass bank samples {most_taps} (ceilings {} and {})",
                32 * UNIT_READS_PER_SAMPLE,
                32 * UNIT_READS_PER_SAMPLE * low_pass_taps(rate) as u64
            );
        }
        assert_eq!(
            [22050.0, 44100.0, 48000.0, 96000.0, 192000.0].map(low_pass_taps),
            [66, 33, 30, 15, 0]
        );
    }
    #[test]
    fn the_highest_keys_pitch_is_as_written() {
        assert!((HIGHEST_KEY_HZ / prepared_hz(HIGHEST_KEY) - 1.0).abs() < 1e-14);
        assert!((FASTEST_READ - 3.3635).abs() < 1e-4);
        assert_eq!((PLAIN_LOWEST_CENTS, PLAIN_HIGHEST_CENTS), (5950.0, 7950.0));
    }
    #[test]
    fn the_low_pass_table_is_the_windowed_sinc() {
        // The table made when the core is compiled, against the same curve
        // from the maths library: sinc(x) under a raised cosine 4 zero
        // crossings wide.
        for (i, held) in KERNEL.iter().enumerate().take(KERNEL_LEN - 1) {
            let x = i as f64 / KERNEL_STEPS as f64;
            let sinc = if i == 0 {
                1.0
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
            };
            let window = (std::f64::consts::PI * x / (2.0 * LOW_PASS_ZEROS as f64)).cos();
            let want = sinc * window * window;
            assert!((f64::from(*held) - want).abs() < 1e-6, "entry {i}");
        }
        assert_eq!(KERNEL[KERNEL_LEN - 1], 0.0);
        assert!(KERNEL[KERNEL_LEN - 2].abs() < 1e-6);
    }
    #[test]
    fn no_unit_read_takes_more_bank_samples_than_stated_whatever_the_jump() {
        // During a key change the outgoing key sings the asked pitch, so a
        // jump from low in the bank to the highest pitch reads a low key
        // many times faster than key 79 is ever read (key 60 at ten times
        // its rate). One low-passed read of a unit still takes at most
        // `low_pass_taps` bank samples, at every rate, and a sample's reads
        // together at most `UNIT_READS_PER_SAMPLE` times that per voice.
        let top = HIGHEST_HZ * 0.9999;
        for rate in [22050.0, 44100.0, 48000.0, 96000.0] {
            for from in [6000.0, 6431.0, 7050.0, 7900.0] {
                let mut s = Singer::new(rate);
                for i in 0..32 {
                    s.on_pitch(i, hz(from), [9, 16, 2, -1][i as usize % 4], 0.7)
                        .unwrap();
                }
                render(&mut s, 0.1);
                most_taps_of_one_read();
                let (mut most_one, mut most_all) = (0, 0);
                for n in 0..(0.4 * rate) as usize {
                    // Up to the top, back into the bank, and up again.
                    let t = n as f64 / rate;
                    let asked = if (t / 0.1) as usize % 2 == 0 {
                        top
                    } else {
                        hz(from)
                    };
                    for i in 0..32 {
                        s.set_pitch(i, asked).unwrap();
                    }
                    let (_, before) = units_and_taps();
                    s.sample();
                    let taps = units_and_taps().1 - before;
                    most_one = most_one.max(most_taps_of_one_read());
                    most_all = most_all.max(taps);
                    assert!(
                        taps <= 32 * UNIT_READS_PER_SAMPLE * low_pass_taps(rate) as u64,
                        "rate={rate} from={from} n={n}: {taps} bank samples in one sample"
                    );
                }
                eprintln!(
                    "TAPS rate={rate} from {from} cents: most bank samples in one unit read {most_one} (stated {}), most in one sample for 32 voices {most_all}",
                    low_pass_taps(rate)
                );
                assert!(most_one > 0, "rate={rate}: the low-pass never ran");
                assert!(
                    most_one <= low_pass_taps(rate) as u64,
                    "rate={rate} from {from} cents: one unit read took {most_one} bank samples, stated {}",
                    low_pass_taps(rate)
                );
            }
        }
    }
    #[test]
    fn the_noise_of_f_and_s_takes_no_low_pass_at_any_rate() {
        // Above the range the noise of "f" and "s" is read at its recorded
        // speed, so nothing of it folds back that did not inside the range:
        // it is read plainly at every output rate, 44.1 kHz included, where
        // a plain read already advances more than one bank sample.
        for rate in [44100.0, 48000.0, 22050.0] {
            for g in [-3, -1] {
                let mut s = Singer::new(rate);
                s.on_pitch(1, hz(8600.0), g, 0.7).unwrap();
                let (_, before) = units_and_taps();
                // The consonant lasts 60 ms at least; the vowel has not begun.
                render(&mut s, 0.055);
                assert_eq!(
                    units_and_taps().1,
                    before,
                    "rate={rate} class {g}: the noise was low-passed"
                );
            }
        }
    }
    #[test]
    fn a_note_within_50_cents_of_the_recorded_range_is_read_plainly() {
        // Neither switch touches a note that starts and stays within 50
        // cents of the recorded range (keys 60 to 79): no consonant at
        // recorded length, no low-passed read, at a rate whose plain read
        // already advances more than one bank sample per rendered sample.
        // MeloPresto Jammer's default Reference Pitch puts every note 0.028
        // cent below its key: Do₀ lies at 5999.972 cents.
        for rate in [44100.0, 48000.0] {
            let (_, before) = units_and_taps();
            let mut s = Singer::new(rate);
            for (i, cents) in [6000.0, 7900.0, 6950.0, 5999.972, 7899.972, 5951.0, 7949.0]
                .iter()
                .enumerate()
            {
                s.on_pitch(i as i32, hz(*cents), 2, 0.7).unwrap();
                assert!(s.voices[i].onset.is_none(), "{cents}");
            }
            render(&mut s, 0.2);
            assert_eq!(units_and_taps().1, before);
        }
        // A cent further out, both apply.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(7951.0), 2, 0.7).unwrap();
        s.on_pitch(2, hz(5949.0), 2, 0.7).unwrap();
        assert!(s.voices[0].onset.is_some() && s.voices[1].onset.is_some());
        let (_, before) = units_and_taps();
        render(&mut s, 0.2);
        assert!(
            units_and_taps().1 > before,
            "no low-passed read at 7951 cents"
        );
        // A host note on a key of the recorded range lies inside; one a key
        // below or above it does not.
        let mut s = Singer::new(48000.0);
        s.on(1, 60, 0.0, 0.7);
        s.on(2, 79, 0.0, 0.7);
        s.on(3, 59, 0.0, 0.7);
        s.on(4, 80, 0.0, 0.7);
        assert!(s.voices[0].onset.is_none() && s.voices[1].onset.is_none());
        assert!(s.voices[2].onset.is_some() && s.voices[3].onset.is_some());
    }
    #[test]
    fn a_key_change_asked_during_a_consonant_waits_for_the_vowel() {
        // Below the range on "m" (36 ms): the pitch jumps 700 cents into the
        // bank 5 ms after NoteOn. The consonant goes on from key 60, at the
        // new pitch; the key change starts when the vowel does, and ends at
        // the key nearest the pitch.
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, hz(5900.0), 2, 0.7).unwrap();
        render(&mut s, 0.005);
        s.set_pitch(1, hz(6600.0)).unwrap();
        let vowel_at = s.voices[0].onset.unwrap().vowel_at;
        assert_eq!(vowel_at, 1728);
        while s.clock < vowel_at {
            assert!(matches!(s.voices[0].change, Change::Steady));
            assert_eq!(s.voices[0].reader.key, 60);
            assert_honoured(&s.voices[0], hz(6600.0), "during the consonant");
            s.sample();
        }
        s.sample();
        assert!(!matches!(s.voices[0].change, Change::Steady));
        for _ in 0..change_samples(hz(6600.0), 48000.0) {
            assert_honoured(&s.voices[0], hz(6600.0), "during the change");
            s.sample();
        }
        assert!(matches!(s.voices[0].change, Change::Steady));
        assert_eq!(s.voices[0].reader.key, 66);
    }
    #[test]
    fn a_glide_during_a_consonant_makes_no_step() {
        // A voiced consonant sung at its recorded length follows a glide of
        // 600 cents in 30 ms, below the range and above it, with no step
        // larger than those of the same consonant held.
        for (from, to) in [(5000.0, 5600.0), (8300.0, 8900.0), (5400.0, 4800.0)] {
            for g in [0, 1, 2] {
                let held = |cents: f64| {
                    let mut s = Singer::new(48000.0);
                    s.on_pitch(1, hz(cents), g, 0.7).unwrap();
                    let x = render(&mut s, 0.030);
                    largest_step(&x, 0, x.len())
                };
                let mut s = Singer::new(48000.0);
                s.on_pitch(1, hz(from), g, 0.7).unwrap();
                let x: Vec<f32> = (0..1440)
                    .map(|i| {
                        s.set_pitch(1, hz(from + (to - from) * i as f64 / 1440.0))
                            .unwrap();
                        s.sample()
                    })
                    .collect();
                let step = largest_step(&x, 0, x.len());
                let around = held(from).max(held(to));
                assert!(
                    step <= 1.3 * around,
                    "class {g} from {from} to {to}: step {step}, held {around}"
                );
            }
        }
    }
    #[test]
    fn a_held_note_crosses_the_edges_of_the_plain_reading_without_a_step() {
        // The plain reading ends 50 cents outside the recorded range. A held
        // note glided across 7950 cents and on across the end of the
        // low-pass's blend (`LOW_PASS_BLEND_CENTS` further), and one glided
        // across 5950 cents, each there and back: at each crossing the
        // largest step between samples is no larger than those around it.
        for (from, to, edges) in [
            (7900.0, 8150.0, vec![7950.0, 7950.0 + LOW_PASS_BLEND_CENTS]),
            (6000.0, 5850.0, vec![5950.0]),
        ] {
            let mut s = Singer::new(48000.0);
            s.on_pitch(1, hz(from), 1, 0.7).unwrap();
            let mut x = render(&mut s, 0.3);
            let mut marks = Vec::new();
            let (n, mut last) = (96000, from);
            for i in 0..n {
                let f = i as f64 / n as f64;
                let c = from + (to - from) * (1.0 - (2.0 * f - 1.0).abs());
                for edge in &edges {
                    if (last - edge).signum() != (c - edge).signum() {
                        marks.push(x.len());
                    }
                }
                last = c;
                s.set_pitch(1, hz(c)).unwrap();
                x.push(s.sample());
            }
            assert_eq!(marks.len(), 2 * edges.len());
            for at in marks {
                let inside = largest_step(&x, at - 48, at + 48);
                let around =
                    largest_step(&x, at - 4800, at - 48).max(largest_step(&x, at + 48, at + 4800));
                eprintln!("STEP from {from}: at sample {at} the largest step is {inside:.5}, around it {around:.5}");
                assert!(
                    inside <= 1.05 * around,
                    "from {from}: step at {at}: {inside} against {around}"
                );
            }
        }
    }
}
