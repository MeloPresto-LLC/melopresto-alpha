//! `dt-tuning` — the temperament-general Dynamic Tonality tuning core.
//!
//! Owns the 2032 DTf0 fundamental mapping, the DTSpectrum partial placement
//! (`string_modes_into`), the Tone Diamond derived controls, and the checked JI-map
//! parser. It takes raw numeric parameters (cents, partial arrays, scalar controls)
//! — never a MeloPresto Sound preset or a file format — so it stays a library, not a
//! platform, and carries no syntonic-naming vocabulary (`NAM-005`). The named map
//! catalog, the MeloPresto Sound format, and temperament-name resolution live in `melo-sound`.

#[cfg(feature = "reference-2032-tables")]
use std::collections::HashMap;

use dt_synth::ResonatorMode;

pub mod blue_axis;
mod dtf0_jk_array;
use dtf0_jk_array::DTF0_JK_ARRAY_2032;


/// The spine reads an Arousal position from -1 to +1; a position outside is
/// held at the nearer end.
const AROUSAL_MIN: f32 = -1.0;
const AROUSAL_MAX: f32 = 1.0;
/// Richness is carried in percent of full richness. The spine multiplies by
/// this unit and the placement divides by it again, so it shapes nothing.
const RICHNESS_PERCENT: f32 = 100.0;

/// The numbers with which an instrument turns Arousal into partials and
/// loudness. They are the instrument's own choice, not part of what Arousal
/// means: a caller states them for every placement and this crate holds none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArousalParameters {
    /// The boost of the highest prime band at full positive richness; lower
    /// bands get a share by their rank.
    pub richness_band_boost_max: f32,
    /// The doppelganger offset at full positive Arousal, as a fraction of
    /// the host partial's ERB (equivalent rectangular bandwidth).
    pub doppelganger_width_erb_fraction_max: f32,
    /// The power of positive Arousal that scales the doppelganger offset.
    pub doppelganger_width_exponent: f32,
    /// The gain of each doppelganger relative to its host at full positive
    /// Arousal. The gain grows as the square of positive Arousal.
    pub doppelganger_pair_energy_max: f32,
    /// The largest doppelganger gain relative to its host when Arousal and
    /// the doppelganger component add up.
    pub doppelganger_pair_energy_ceiling: f32,
    /// The brightness offset at Arousal +1 (on the 0 to 200 brightness scale).
    pub brightness_offset_max: f32,
    /// The brightness offset that gives the full spectral tilt.
    pub brightness_tilt_divisor: f32,
    /// The power of the partial number applied at full spectral tilt.
    pub brightness_tilt_exponent: f32,
    /// The master gain change at Arousal +1, in decibels.
    pub master_gain_db_max: f32,
    /// Amplitude shimmer of host partials at full activity.
    pub host_shimmer_depth: f32,
    pub host_shimmer_rate_hz: f32,
    /// Amplitude shimmer of doppelgangers at full activity.
    pub doppelganger_shimmer_depth: f32,
    pub doppelganger_shimmer_rate_hz: f32,
    /// Frequency jitter of doppelgangers at full activity.
    pub doppelganger_jitter_depth: f32,
    pub doppelganger_jitter_rate_hz: f32,
}

/// Arousal as it reaches the placement: the instrument's numbers and the
/// current positions of Arousal and of its component controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArousalPlacement {
    pub parameters: ArousalParameters,
    /// The overall Arousal position, when it is engaged.
    pub arousal: Option<f32>,
    pub richness: f32,
    pub doppelganger: f32,
    pub brightness_offset: f32,
    /// The share of the energy that negative richness removes and gives back
    /// to the remaining partials, 0 to 1.
    pub retained_energy: f32,
    pub host_shimmer_activity: f32,
    pub dop_shimmer_activity: f32,
    pub dop_jitter_activity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostPartial {
    pub freq_hz: f32,
    pub gain: f32,
    pub rate_hz: f32,
    pub osc_amp: f32,
    pub partial: usize,
    pub shimmer_depth: f32,
    pub shimmer_rate_hz: f32,
    pub shimmer_phase: f32,
    pub jitter_depth: f32,
    pub jitter_rate_hz: f32,
    pub jitter_phase: f32,
}

impl HostPartial {
    #[cfg(test)]
    const fn silent() -> Self {
        Self {
            freq_hz: 0.0,
            gain: 0.0,
            rate_hz: 10.0,
            osc_amp: 0.0,
            partial: 0,
            shimmer_depth: 0.0,
            shimmer_rate_hz: 0.0,
            shimmer_phase: 0.0,
            jitter_depth: 0.0,
            jitter_rate_hz: 0.0,
            jitter_phase: 0.0,
        }
    }

    fn resonator_mode(self) -> ResonatorMode {
        ResonatorMode {
            freq_hz: self.freq_hz,
            gain: self.gain,
            rate_hz: self.rate_hz,
            osc_amp: self.osc_amp,
            shimmer_depth: self.shimmer_depth,
            shimmer_rate_hz: self.shimmer_rate_hz,
            shimmer_phase: self.shimmer_phase,
            jitter_depth: self.jitter_depth,
            jitter_rate_hz: self.jitter_rate_hz,
            jitter_phase: self.jitter_phase,
        }
    }

    fn with_host_shimmer(mut self, depth: f32, rate_hz: f32) -> Self {
        if depth > 0.0 {
            self.shimmer_depth = depth;
            self.shimmer_rate_hz = rate_hz;
            self.shimmer_phase = activity_phase_seed(self.partial, 0);
        }
        self
    }

    fn with_dop_activity(
        mut self,
        side: u32,
        shimmer_depth: f32,
        shimmer_rate_hz: f32,
        jitter_depth: f32,
        jitter_rate_hz: f32,
    ) -> Self {
        self.shimmer_depth = 0.0;
        self.shimmer_rate_hz = 0.0;
        self.shimmer_phase = 0.0;
        self.jitter_depth = 0.0;
        self.jitter_rate_hz = 0.0;
        self.jitter_phase = 0.0;
        if shimmer_depth > 0.0 {
            self.shimmer_depth = shimmer_depth;
            self.shimmer_rate_hz = shimmer_rate_hz;
            self.shimmer_phase = activity_phase_seed(self.partial, 10 + side);
        }
        if jitter_depth > 0.0 {
            self.jitter_depth = jitter_depth;
            self.jitter_rate_hz = jitter_rate_hz;
            self.jitter_phase = activity_phase_seed(self.partial, 20 + side);
        }
        self
    }
}

fn activity_phase_seed(partial: usize, salt: u32) -> f32 {
    let mut x = (partial as u32)
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(salt.wrapping_mul(0x85EB_CA6B));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    (x as f32 / u32::MAX as f32) * std::f32::consts::TAU
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArousalSpine {
    pub richness: f32,
    pub doppel_width_erb_fraction: f32,
    pub doppel_pair_energy: f32,
    pub brightness_offset: f32,
    pub master_db: f32,
}

pub fn arousal_spine(arousal: f32, parameters: &ArousalParameters) -> ArousalSpine {
    let value = arousal.clamp(AROUSAL_MIN, AROUSAL_MAX);
    let positive = value.max(0.0);
    let doppel_width = positive.powf(parameters.doppelganger_width_exponent);
    let doppel_energy = positive * positive;
    ArousalSpine {
        richness: value * RICHNESS_PERCENT,
        doppel_width_erb_fraction: doppel_width * parameters.doppelganger_width_erb_fraction_max,
        doppel_pair_energy: doppel_energy * parameters.doppelganger_pair_energy_max,
        brightness_offset: value * parameters.brightness_offset_max,
        master_db: value * parameters.master_gain_db_max,
    }
}

pub fn arousal_master_gain_multiplier(arousal: f32, parameters: &ArousalParameters) -> f32 {
    10.0_f32.powf(arousal_spine(arousal, parameters).master_db / 20.0)
}

/// The two controls derived from a Tone Diamond point.
///
/// `lambda` feeds DTSpectrum (harmonic <-> tempered partial blend); `gamma` feeds
/// DTf0 (regular-tempered vs. reverse-mapped-JI fundamental blend; its sign selects
/// the side, its magnitude the blend).
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ToneDiamondControls {
    pub lambda: f32,
    pub gamma: f32,
}

impl ToneDiamondControls {
    /// The controls of a Tone Diamond point `(x, y)` inside the diamond. This
    /// is the one copy of the formula: X alone is not the spectral-match
    /// amount when Y is nonzero.
    pub fn from_point(x: f32, y: f32) -> Self {
        Self {
            lambda: ((x - y.abs() * 0.5) * 0.01).clamp(0.0, 1.0),
            gamma: (y * 0.01).clamp(-1.0, 1.0),
        }
    }
}

// --- current tuning -----------------------------------------------------------

/// Why a [`DtTuning`] was refused. Each variant carries the refused value;
/// [`DtTuningError::detail`] is the sentence for logs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DtTuningError {
    /// The period is not finite or not above zero cents.
    PeriodNotPositive { value: f64 },
    /// The generator is not finite or is below zero cents.
    GeneratorNegative { value: f64 },
    /// The Reference Pitch frequency is not finite or not above zero Hz.
    ReferenceNotPositive { value: f64 },
    /// A Tone Diamond coordinate (`name` is `x` or `y`) is not finite or is
    /// outside `min..=max`.
    ToneDiamondOutOfRange { name: &'static str, value: f32, min: f32, max: f32 },
    /// The Tone Diamond point is inside both coordinate ranges but outside
    /// the diamond.
    ToneDiamondOutsideDiamond { x: f32, y: f32 },
}

impl DtTuningError {
    pub const fn detail(self) -> &'static str {
        match self {
            Self::PeriodNotPositive { .. } => "period width must be finite and positive",
            Self::GeneratorNegative { .. } => "generator width must be finite and nonnegative",
            Self::ReferenceNotPositive { .. } => "reference frequency must be finite and positive",
            Self::ToneDiamondOutOfRange { .. } => "Tone Diamond coordinate is non-finite or outside its range",
            Self::ToneDiamondOutsideDiamond { .. } => "Tone Diamond point lies outside the diamond",
        }
    }
}

impl std::fmt::Display for DtTuningError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.detail())
    }
}

impl std::error::Error for DtTuningError {}

/// The Tone Diamond's coordinate ranges: `x` from 0 to 100, `y` from -100 to 100.
const TONE_DIAMOND_X_RANGE: (f32, f32) = (0.0, 100.0);
const TONE_DIAMOND_Y_RANGE: (f32, f32) = (-100.0, 100.0);

/// The numbers of the tuning that changes during performance: the period and
/// the generator in cents, the Reference Pitch frequency in Hz, and the Tone
/// Diamond point `(x, y)`. Every value is checked when the tuning is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DtTuning {
    period_cents: f64,
    generator_cents: f64,
    reference_tone_hz: f64,
    tone_diamond_x: f32,
    tone_diamond_y: f32,
}

impl DtTuning {
    pub fn new(
        period_cents: f64,
        generator_cents: f64,
        reference_tone_hz: f64,
        tone_diamond_x: f32,
        tone_diamond_y: f32,
    ) -> std::result::Result<Self, DtTuningError> {
        if !period_cents.is_finite() || period_cents <= 0.0 {
            return Err(DtTuningError::PeriodNotPositive { value: period_cents });
        }
        if !generator_cents.is_finite() || generator_cents < 0.0 {
            return Err(DtTuningError::GeneratorNegative { value: generator_cents });
        }
        if !reference_tone_hz.is_finite() || reference_tone_hz <= 0.0 {
            return Err(DtTuningError::ReferenceNotPositive { value: reference_tone_hz });
        }
        for (name, value, (min, max)) in [
            ("y", tone_diamond_y, TONE_DIAMOND_Y_RANGE),
            ("x", tone_diamond_x, TONE_DIAMOND_X_RANGE),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(DtTuningError::ToneDiamondOutOfRange { name, value, min, max });
            }
        }
        let x_min = tone_diamond_y.abs() * 0.5;
        let x_max = 100.0 - x_min;
        if !(x_min..=x_max).contains(&tone_diamond_x) {
            return Err(DtTuningError::ToneDiamondOutsideDiamond { x: tone_diamond_x, y: tone_diamond_y });
        }
        Ok(Self {
            period_cents,
            generator_cents,
            reference_tone_hz,
            tone_diamond_x,
            tone_diamond_y,
        })
    }

    pub const fn period_cents(self) -> f64 {
        self.period_cents
    }

    pub const fn generator_cents(self) -> f64 {
        self.generator_cents
    }

    pub const fn reference_tone_hz(self) -> f64 {
        self.reference_tone_hz
    }

    pub const fn tone_diamond_x(self) -> f32 {
        self.tone_diamond_x
    }

    pub const fn tone_diamond_y(self) -> f32 {
        self.tone_diamond_y
    }

    /// The controls of this tuning's Tone Diamond point.
    pub fn controls(self) -> ToneDiamondControls {
        ToneDiamondControls::from_point(self.tone_diamond_x, self.tone_diamond_y)
    }
}

// --- DTf0 (2032 note index -> f0 Hz) ---------------------------------------

/// Why a table of just-intonation pitches was refused: a prime map that is
/// no temperament.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dtf0JiMapError {
    /// The prime map's period row and generator row are not independent.
    PrimeMapRowsDependent,
    /// The prime map's comma involves neither the prime 3 nor the prime 5.
    PrimeMapCommaWithoutThreeOrFive,
}

impl std::fmt::Display for Dtf0JiMapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::PrimeMapRowsDependent => {
                f.write_str("a prime map's period row and generator row must be independent")
            }
            Self::PrimeMapCommaWithoutThreeOrFive => {
                f.write_str("a prime map's comma must involve the prime 3 or the prime 5")
            }
        }
    }
}

impl std::error::Error for Dtf0JiMapError {}

/// A 2032 `jkArray` note index the table does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dtf0NoteOutsideTable {
    pub note: u16,
}

impl std::fmt::Display for Dtf0NoteOutsideTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DTf0 note {} is outside 2032 jkArray", self.note)
    }
}

impl std::error::Error for Dtf0NoteOutsideTable {}

/// JI bank selected by 2032's `p DTf0` gamma gate.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Dtf0JiSide {
    Top,
    Bottom,
}

impl Dtf0JiSide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

/// A temperament's just-intonation pitches: for a lattice position `(j, k)`
/// (periods and generators from the reference tone), the pitch in cents that
/// the Tone Diamond's vertical coordinate pulls the note toward.
///
/// The pitches are computed from the temperament's prime map
/// ([`Dtf0JiMap::from_prime_map`], owner decision 2026-11-14): no table is
/// stored. Only with the feature `reference-2032-tables`, which only the
/// tests of `melo-sound` turn on, does `Dtf0JiMap::from_2032_temperament_str`
/// read the tables 2032 ships in its own temperament files, so that those
/// tests can compare the two (`KERN-006`: no app reads 2032 files).
#[derive(Debug, Clone, Default)]
pub struct Dtf0JiMap {
    prime_map: Option<PrimeMap5Limit>,
    #[cfg(feature = "reference-2032-tables")]
    top: HashMap<(i16, i16), f64>,
    #[cfg(feature = "reference-2032-tables")]
    bottom: HashMap<(i16, i16), f64>,
}

/// How a rank-2 temperament maps the primes 2, 3 and 5: each prime as a whole
/// number of periods and a whole number of generators.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct PrimeMap5Limit {
    /// Periods in the primes 2, 3 and 5.
    periods: [i64; 3],
    /// Generators in the primes 2, 3 and 5.
    generators: [i64; 3],
    /// The temperament's comma as exponents of 2, 3 and 5 with no common
    /// factor: every ratio that differs from another by a power of it lands
    /// on the same lattice position.
    comma: [i64; 3],
}

const LOG2_OF_3: f64 = 1.584_962_500_721_156_2;
const LOG2_OF_5: f64 = 2.321_928_094_887_362_3;

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl PrimeMap5Limit {
    fn new(periods: [i32; 3], generators: [i32; 3]) -> std::result::Result<Self, Dtf0JiMapError> {
        let p = periods.map(i64::from);
        let g = generators.map(i64::from);
        let cross = [
            p[1] * g[2] - p[2] * g[1],
            p[2] * g[0] - p[0] * g[2],
            p[0] * g[1] - p[1] * g[0],
        ];
        let divisor = gcd(gcd(cross[0], cross[1]), cross[2]);
        if divisor == 0 {
            return Err(Dtf0JiMapError::PrimeMapRowsDependent);
        }
        let comma = cross.map(|value| value / divisor);
        if comma[1] == 0 && comma[2] == 0 {
            return Err(Dtf0JiMapError::PrimeMapCommaWithoutThreeOrFive);
        }
        Ok(Self {
            periods: p,
            generators: g,
            comma,
        })
    }

    /// One ratio `2^a * 3^b * 5^c` that the map sends to `(j, k)`, as
    /// `[a, b, c]`; `None` when no ratio lands there.
    fn one_ratio_at(&self, j: i64, k: i64) -> Option<[i64; 3]> {
        let (p, g) = (self.periods, self.generators);
        for free in [2_usize, 1, 0] {
            let (u, v) = match free {
                2 => (0, 1),
                1 => (0, 2),
                _ => (1, 2),
            };
            let determinant = p[u] * g[v] - p[v] * g[u];
            if determinant == 0 {
                continue;
            }
            // Along the line of solutions the free exponent takes every
            // residue modulo `determinant`, so one of these values has whole
            // numbers for the other two exponents, or no ratio lands here.
            for value in 0..determinant.abs() {
                let jj = j - value * p[free];
                let kk = k - value * g[free];
                let at_u = jj * g[v] - p[v] * kk;
                let at_v = p[u] * kk - g[u] * jj;
                if at_u % determinant == 0 && at_v % determinant == 0 {
                    let mut exponents = [0_i64; 3];
                    exponents[free] = value;
                    exponents[u] = at_u / determinant;
                    exponents[v] = at_v / determinant;
                    return Some(exponents);
                }
            }
            return None;
        }
        None
    }

    /// The just-intonation pitch in cents at `(j, k)`.
    ///
    /// Among all ratios `2^a * 3^b * 5^c` the map sends to `(j, k)`, the two
    /// with the smallest `b^2 + c^2` are taken and the pitch is the midpoint
    /// of theirs. Those ratios differ by powers of the comma, so they are the
    /// two nearest the minimum along one line. When two ratios tie for second
    /// place, `Top` takes the lower pitch and `Bottom` the higher.
    fn cents_at(&self, side: Dtf0JiSide, j: i16, k: i16) -> Option<f64> {
        let start = self.one_ratio_at(i64::from(j), i64::from(k))?;
        let n = self.comma;
        let denominator = n[1] * n[1] + n[2] * n[2];
        let numerator = -(start[1] * n[1] + start[2] * n[2]);
        let nearest_below = numerator.div_euclid(denominator);
        let mut candidates = [(0_i64, 0.0_f64); 4];
        for (slot, step) in (nearest_below - 1..=nearest_below + 2).enumerate() {
            let a = start[0] + step * n[0];
            let b = start[1] + step * n[1];
            let c = start[2] + step * n[2];
            let cents = 1200.0 * (a as f64 + b as f64 * LOG2_OF_3 + c as f64 * LOG2_OF_5);
            candidates[slot] = (b * b + c * c, cents);
        }
        candidates.sort_by(|left, right| {
            left.0.cmp(&right.0).then_with(|| match side {
                Dtf0JiSide::Top => left.1.total_cmp(&right.1),
                Dtf0JiSide::Bottom => right.1.total_cmp(&left.1),
            })
        });
        Some((candidates[0].1 + candidates[1].1) / 2.0)
    }
}

impl Dtf0JiMap {
    /// The just-intonation pitches of the temperament whose prime map sends
    /// the primes 2, 3 and 5 to `periods` and `generators` (the first three
    /// columns of a temperament file's `prime_map_11limit` rows).
    pub fn from_prime_map(
        periods: [i32; 3],
        generators: [i32; 3],
    ) -> std::result::Result<Self, Dtf0JiMapError> {
        Ok(Self {
            prime_map: Some(PrimeMap5Limit::new(periods, generators)?),
            ..Self::default()
        })
    }

    /// Reads the `Top_nPer_nGen` and `Bot_nPer_nGen` tables of a 2032
    /// temperament file. Refuses a non-finite entry, a repeated coordinate
    /// and a file with neither table, with a sentence saying which.
    #[cfg(feature = "reference-2032-tables")]
    pub fn from_2032_temperament_str(contents: &str) -> std::result::Result<Self, String> {
        let mut map = Self::default();
        for line in contents.split(|c| c == '\n' || c == '\r') {
            if let Some((coord, cents)) = parse_2032_ji_line(line, "Top_nPer_nGen") {
                insert_2032_ji_entry(&mut map.top, Dtf0JiSide::Top, coord, cents)?;
            } else if let Some((coord, cents)) = parse_2032_ji_line(line, "Bot_nPer_nGen") {
                insert_2032_ji_entry(&mut map.bottom, Dtf0JiSide::Bottom, coord, cents)?;
            }
        }
        if map.top.is_empty() && map.bottom.is_empty() {
            Err("2032 temperament file did not contain Top/Bot_nPer_nGen tables".to_string())
        } else {
            Ok(map)
        }
    }

    pub fn lookup(&self, side: Dtf0JiSide, j: i16, k: i16) -> Option<f64> {
        if let Some(prime_map) = &self.prime_map {
            return prime_map.cents_at(side, j, k);
        }
        #[cfg(feature = "reference-2032-tables")]
        {
            match side {
                Dtf0JiSide::Top => self.top.get(&(j, k)),
                Dtf0JiSide::Bottom => self.bottom.get(&(j, k)),
            }
            .copied()
        }
        #[cfg(not(feature = "reference-2032-tables"))]
        {
            None
        }
    }

    /// The lattice positions of a table read from a 2032 temperament file,
    /// for comparing it with the computed pitches. Empty for a computed map.
    #[cfg(feature = "reference-2032-tables")]
    pub fn stored_positions(&self, side: Dtf0JiSide) -> Vec<(i16, i16)> {
        match side {
            Dtf0JiSide::Top => self.top.keys().copied().collect(),
            Dtf0JiSide::Bottom => self.bottom.keys().copied().collect(),
        }
    }
}

/// A `nan`/`inf` cents token or a repeated coordinate in a 2032 temperament
/// file cannot reach `dtf0_frequency` as Ok data.
#[cfg(feature = "reference-2032-tables")]
fn insert_2032_ji_entry(
    table: &mut HashMap<(i16, i16), f64>,
    side: Dtf0JiSide,
    coord: (i16, i16),
    cents: f64,
) -> std::result::Result<(), String> {
    let (j, k) = coord;
    if !cents.is_finite() {
        return Err(format!("DTf0 {} entry ({j}, {k}) has non-finite cents", side.as_str()));
    }
    if table.insert(coord, cents).is_some() {
        return Err(format!("DTf0 {} table repeats coordinate ({j}, {k})", side.as_str()));
    }
    Ok(())
}

#[cfg(feature = "reference-2032-tables")]
fn parse_2032_ji_line(line: &str, prefix: &str) -> Option<((i16, i16), f64)> {
    let line = line.trim();
    let quoted = line.strip_prefix('"')?;
    let after_prefix = quoted.strip_prefix(prefix)?;
    let (coords, rest) = after_prefix.split_once('"')?;
    let mut parts = coords.split_whitespace();
    let j = parts.next()?.parse::<i16>().ok()?;
    let k = parts.next()?.parse::<i16>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let (_, value) = rest.split_once(',')?;
    let cents = value.trim().trim_end_matches(';').trim().parse().ok()?;
    Some(((j, k), cents))
}

/// Computed DTf0 output plus trace values used by fixture-backed tests.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Dtf0Output {
    pub note: u16,
    pub j: i16,
    pub k: i16,
    pub lambda: f64,
    pub gamma: f64,
    pub gamma_effective: f64,
    pub ji_side: Option<Dtf0JiSide>,
    pub regular_cents: f64,
    pub ji_cents: Option<f64>,
    pub cents_total: f64,
    pub log2_ratio: f64,
    pub f0_hz: f64,
}

/// Return the `(j, k)` coordinate for a 2032 `jkArray` note index.
pub fn dtf0_jk_pair_2032(note: u16) -> Option<(i16, i16)> {
    DTF0_JK_ARRAY_2032.get(note as usize).copied()
}

/// Return the lowest 2032 `jkArray` note index whose coordinate is `(j, k)`,
/// the reverse of [`dtf0_jk_pair_2032`]; `None` when the table has no such
/// coordinate.
pub fn dtf0_note_for_jk_2032(j: i16, k: i16) -> Option<u16> {
    let mut note = 0_u16;
    while let Some((pair_j, pair_k)) = dtf0_jk_pair_2032(note) {
        if pair_j == j && pair_k == k {
            return Some(note);
        }
        note += 1;
    }
    None
}

/// 2032 `p DTf0`: note index plus temperament/control state to fundamental Hz.
///
/// `gamma == 0` preserves regular-tempered cents from `j * period + k * generator`;
/// `abs(gamma) == 1` replaces that with the temperament's reverse-mapped 5-limit JI
/// table; intermediate values crossfade.
pub fn dtf0_frequency(
    note: u16,
    tuning: &DtTuning,
    ji_map: &Dtf0JiMap,
) -> std::result::Result<Dtf0Output, Dtf0NoteOutsideTable> {
    let (j, k) = dtf0_jk_pair_2032(note).ok_or(Dtf0NoteOutsideTable { note })?;
    let at = lattice_frequency(j, k, tuning, ji_map);
    Ok(Dtf0Output {
        note,
        j,
        k,
        lambda: at.lambda,
        gamma: at.gamma,
        gamma_effective: at.gamma_effective,
        ji_side: at.ji_side,
        regular_cents: at.regular_cents,
        ji_cents: at.ji_cents,
        cents_total: at.cents_total,
        log2_ratio: at.log2_ratio,
        f0_hz: at.f0_hz,
    })
}

/// The frequency of the note at lattice position `(j, k)` (periods and
/// generators from the reference tone), with the values it was built from.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LatticeFrequency {
    pub lambda: f64,
    pub gamma: f64,
    pub gamma_effective: f64,
    pub ji_side: Option<Dtf0JiSide>,
    pub regular_cents: f64,
    pub ji_cents: Option<f64>,
    pub cents_total: f64,
    pub log2_ratio: f64,
    pub f0_hz: f64,
}

/// The arithmetic of [`dtf0_frequency`] for a note named by its lattice
/// position, not by a 2032 note index. [`dtf0_frequency`] calls this, so a
/// note has one frequency whichever way it is asked for. A [`DtTuning`] is
/// checked when it is made, so every lattice position has a frequency.
pub fn lattice_frequency(
    j: i16,
    k: i16,
    tuning: &DtTuning,
    ji_map: &Dtf0JiMap,
) -> LatticeFrequency {
    let controls = tuning.controls();
    let lambda = controls.lambda as f64;
    let gamma = controls.gamma as f64;
    let regular_cents = j as f64 * tuning.period_cents() + k as f64 * tuning.generator_cents();

    let ji_side = if gamma > 0.0 {
        Some(Dtf0JiSide::Bottom)
    } else if gamma < 0.0 {
        Some(Dtf0JiSide::Top)
    } else {
        None
    };
    let ji_cents = ji_side.and_then(|side| ji_map.lookup(side, j, k));
    let gamma_effective = if ji_cents.is_some() { gamma.abs() } else { 0.0 };
    let cents_total = match ji_cents {
        Some(ji) => (1.0 - gamma_effective) * regular_cents + gamma_effective * ji,
        None => regular_cents,
    };
    let log2_ratio = cents_total / 1200.0;
    let f0_hz = tuning.reference_tone_hz() * 2f64.powf(log2_ratio);

    LatticeFrequency {
        lambda,
        gamma,
        gamma_effective,
        ji_side,
        regular_cents,
        ji_cents,
        cents_total,
        log2_ratio,
        f0_hz,
    }
}

fn max_prime_factor(mut n: usize) -> usize {
    let mut mx = 1usize;
    let mut d = 2usize;
    while d * d <= n {
        while n % d == 0 {
            mx = d;
            n /= d;
        }
        d += 1;
    }
    if n > 1 {
        n
    } else {
        mx
    }
}

/// 2032's explicit `DTSpectrum` partial-index list — 41 entries out to partial 64.
/// These are exactly the partials whose temperament mapping is non-`na`; primes > 11
/// and their multiples are already absent, and the per-preset prime-limit mask narrows
/// further (5/7/11-limit). Iterating this table — not a contiguous `1..=N` — is what
/// lets the string bank reach the high partials (27 … 64).
pub const PARTIALS_2032: [usize; 41] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 16, 18, 20, 21, 22, 24, 25, 27, 28, 30, 32, 33,
    35, 36, 40, 42, 44, 45, 48, 49, 50, 54, 55, 56, 60, 63, 64,
];

pub const PLUCK_POSITION_MIN_PERCENT: f32 = 50.0;
pub const PLUCK_POSITION_MAX_PERCENT: f32 = 99.0;

pub fn effective_pluck_position_percent(position: f32) -> f32 {
    position.clamp(PLUCK_POSITION_MIN_PERCENT, PLUCK_POSITION_MAX_PERCENT)
}

/// Generic inputs to [`string_modes_into`], projected from a MeloPresto Sound preset + temperament
/// at the `melo-sound` boundary so this crate needs no MeloPresto Sound schema types.
pub struct StringModeInputs<'a> {
    pub lambda: f32,
    pub period_cents: f32,
    pub generator_cents: f32,
    pub prime_limit: i32,
    pub pluck_position: f32,
    pub pluck_size: f32,
    pub brightness: f32,
    /// `None` places the partials with no Arousal at all.
    pub arousal: Option<ArousalPlacement>,
    pub material: f32,
    pub decay: f32,
    pub n_period: &'a [Option<i32>],
    pub n_generator: &'a [Option<i32>],
}

/// Glasberg-Moore ERB bandwidth, encoded in `perception/models/S1.json`.
pub fn glasberg_moore_erb_hz(center_frequency_hz: f32) -> f32 {
    24.7 * (4.37 * center_frequency_hz / 1000.0 + 1.0)
}

/// Fixed-capacity scratch for the allocation-free placement pipeline
/// ([`string_modes_into`]). Allocate it once at prepare time (RT-001,
/// RT-003): every later placement reuses the two buffers, which are sized for
/// the full [`PARTIALS_2032`] table and `max_modes` expanded modes, so no
/// audio-thread call grows them.
pub struct StringModeScratch {
    a: Vec<HostPartial>,
    b: Vec<HostPartial>,
}

impl StringModeScratch {
    /// Scratch able to hold every placement result up to `max_modes` modes.
    pub fn with_capacity(max_modes: usize) -> Self {
        let cap = max_modes.max(PARTIALS_2032.len());
        Self {
            a: Vec::with_capacity(cap),
            b: Vec::with_capacity(cap),
        }
    }

    /// The capacity each placement may use without allocating.
    pub fn capacity(&self) -> usize {
        self.a.capacity().min(self.b.capacity())
    }
}

/// Pitched string partials placed by the temperament (DTSpectrum) with spectral
/// matching, voiced by 2032 `p StringGains`, damped by the per-partial frequency-
/// dependent decay, and Nyquist-filtered (`p DTNyqMultiply`).
///
/// Returns modes carrying decay RATE in Hz. The `gain` field is **StringGains / rate**
/// — 2032's `p interleave` value (traced in `2032.mxf`); with `resonators~`'s
/// `a1 = g*sin(w)*(1-r)` this gives a rate-independent input gain (rate-independent
/// plucked attack). `max_partials` caps how many entries of [`PARTIALS_2032`] to use;
/// `sr_hz` drives the Nyquist cutoff; the per-partial `(nPer, nGen)` arrays are at `p - 1`.
///
/// Writes into `out` (cleared first; never grown beyond `max_partials`, so a
/// caller that reserved `max_partials` never allocates) - the one placement
/// algorithm (ARCH-001).
pub fn string_modes_into(
    inp: StringModeInputs,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
    scratch: &mut StringModeScratch,
    out: &mut Vec<ResonatorMode>,
) {
    out.clear();
    let host_partials = string_host_partials_into(inp, f0_hz, max_partials, sr_hz, scratch);
    for partial in host_partials {
        out.push(partial.resonator_mode());
    }
}

#[cfg(test)]
fn string_host_partials(
    inp: StringModeInputs,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
) -> Vec<HostPartial> {
    let mut scratch = StringModeScratch::with_capacity(max_partials);
    string_host_partials_into(inp, f0_hz, max_partials, sr_hz, &mut scratch).to_vec()
}

/// The host partials of a string: the result lives in `scratch` and is
/// returned as a slice of it.
pub fn string_host_partials_into<'s>(
    inp: StringModeInputs,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
    scratch: &'s mut StringModeScratch,
) -> &'s [HostPartial] {
    let StringModeScratch { a, b } = scratch;
    a.clear();
    b.clear();
    let m = inp.lambda;
    let period = inp.period_cents;
    let gen = inp.generator_cents;
    let (richness, doppel_width, doppel_energy, brightness_offset, arousal_activity_gate) =
        match inp.arousal.as_ref() {
            None => (0.0, 0.0, 0.0, 0.0, 0.0),
            Some(placement) => {
                let parameters = &placement.parameters;
                let spine = placement.arousal.map(|value| arousal_spine(value, parameters));
                let richness = spine.map(|s| s.richness).unwrap_or(0.0)
                    + arousal_spine(placement.richness, parameters).richness;
                let doppel_spine = arousal_spine(placement.doppelganger, parameters);
                let doppel_width = spine.map(|s| s.doppel_width_erb_fraction).unwrap_or(0.0)
                    + doppel_spine.doppel_width_erb_fraction;
                let doppel_energy = spine.map(|s| s.doppel_pair_energy).unwrap_or(0.0)
                    + doppel_spine.doppel_pair_energy;
                let brightness_offset = spine.map(|s| s.brightness_offset).unwrap_or(0.0)
                    + arousal_spine(placement.brightness_offset, parameters).brightness_offset;
                let gate = if placement.arousal.unwrap_or(0.0) > 0.0 {
                    1.0
                } else {
                    0.0
                };
                (richness, doppel_width, doppel_energy, brightness_offset, gate)
            }
        };
    let effective_brightness = inp.brightness + brightness_offset;
    // The spectral tilt Arousal's brightness offset gives, with its power.
    let arousal_tilt = inp.arousal.as_ref().map(|placement| {
        (
            (-brightness_offset / placement.parameters.brightness_tilt_divisor).clamp(-1.0, 1.0),
            placement.parameters.brightness_tilt_exponent,
        )
    });

    let pi = std::f32::consts::PI;
    let pos = effective_pluck_position_percent(inp.pluck_position) / 100.0;
    let sz = (inp.pluck_size / 100.0).clamp(0.0, 1.0);
    let br = effective_brightness.clamp(0.0, 200.0) / 100.0;
    let e_exp = 2.0 * pos + br - 1.0;
    let comb_den = (pi * pos).sin().abs().max(1.0e-3);

    // material/decay carry the documented 2032 ranges ([0, 200] each, per the
    // melo-api LiveParamDescriptor table); a directly-loaded preset bypasses
    // the live setters' clamps, so bound them here like brightness above.
    let rho = inp.material.clamp(0.0, 200.0) / 100.0;
    let decay_ctl = inp.decay.clamp(1.0, 200.0);
    let sig = std::f32::consts::LN_10 * 3.0 / (decay_ctl / 10.0); // ln(1000) = 3*ln(10)

    let richness_amount = (richness / RICHNESS_PERCENT).clamp(-1.0, 1.0);
    let richness_active = richness_amount.abs() > 1.0e-6;
    let spectral_arousal_active =
        richness_active || doppel_width > 1.0e-6 || doppel_energy > 1.0e-6;

    // DTSpectrum prime-limit mask: 0/1/2 -> 5/7/11-limit. Richness stays within
    // the preset's declared limit so an instrument's prime-limit identity is preserved.
    let preset_limit = match inp.prime_limit {
        0 => 5,
        1 => 7,
        _ => 11,
    };
    let limit = preset_limit;
    let nyquist = sr_hz * 0.5; // p DTNyqMultiply: keep only freq < sr/2

    let np = inp.n_period;
    let ng = inp.n_generator;

    let out = a;
    for &p in PARTIALS_2032.iter().take(max_partials) {
        if p == 0 || p > np.len() || p > ng.len() {
            continue; // temperament table doesn't define this partial
        }
        let (a, b) = match (np[p - 1], ng[p - 1]) {
            (Some(a), Some(b)) => (a as f32, b as f32),
            _ => continue, // `na` entry
        };
        if max_prime_factor(p) > limit {
            continue; // dropped at this preset's prime limit
        }
        let pf = p as f32;
        let harmonic = 1200.0 * pf.log2();
        let matched = a * period + b * gen;
        let cents = m * matched + (1.0 - m) * harmonic;
        let freq = f0_hz * 2f32.powf(cents / 1200.0);
        if freq >= nyquist {
            continue; // p DTNyqMultiply: drop partials at/above Nyquist
        }
        let comb = (pi * pos * pf).sin().abs() / (comb_den * pf.powf(e_exp));
        let geo = pf.powf(-br);
        let mut gain = sz * comb + (1.0 - sz) * geo;
        if let Some((tilt, exponent)) = arousal_tilt {
            if tilt.abs() > 1.0e-6 {
                gain *= pf.powf(tilt * exponent);
            }
        }
        let rate = (freq * 0.0034).max(1.0e-9).powf(rho) * sig;
        // 2032 `p interleave`: gain field = StringGains / rate (rate-independent attack).
        let gain_field = gain / if rate > 1.0e-6 { rate } else { 1.0e-6 };
        out.push(HostPartial {
            freq_hz: freq,
            gain: gain_field,
            rate_hz: rate,
            osc_amp: 2.0 / pf,
            partial: p,
            shimmer_depth: 0.0,
            shimmer_rate_hz: 0.0,
            shimmer_phase: 0.0,
            jitter_depth: 0.0,
            jitter_rate_hz: 0.0,
            jitter_phase: 0.0,
        });
    }
    match inp.arousal.as_ref().filter(|_| spectral_arousal_active) {
        Some(placement) => {
            let parameters = &placement.parameters;
            // a (host partials) → b (rich) → a (expanded)
            apply_richness_retained_energy_with_preset_limit_into(
                out,
                richness,
                placement.retained_energy,
                preset_limit,
                parameters.richness_band_boost_max,
                b,
            );
            expand_doppelgangers_with_activity_into(
                b,
                doppel_width,
                doppel_energy,
                sr_hz,
                max_partials,
                placement.host_shimmer_activity * arousal_activity_gate,
                placement.dop_shimmer_activity * arousal_activity_gate,
                placement.dop_jitter_activity * arousal_activity_gate,
                parameters,
                out,
            );
            &out[..]
        }
        None => &out[..],
    }
}

/// Stable ascending-frequency order without heap allocation (binary
/// insertion; the inputs are at most `MAX_MODES` long). Equal frequencies
/// keep their arrival order, exactly as the previous `sort_by` did.
fn sort_by_freq_stable(modes: &mut [HostPartial]) {
    for i in 1..modes.len() {
        let mut j = i;
        while j > 0
            && modes[j - 1].freq_hz.total_cmp(&modes[j].freq_hz) == std::cmp::Ordering::Greater
        {
            modes.swap(j - 1, j);
            j -= 1;
        }
    }
}

#[cfg(test)]
fn apply_richness_retained_energy(
    modes: &[HostPartial],
    richness: f32,
    retained_energy: f32,
    richness_band_boost_max: f32,
) -> Vec<HostPartial> {
    apply_richness_retained_energy_with_preset_limit(
        modes,
        richness,
        retained_energy,
        11,
        richness_band_boost_max,
    )
}

#[cfg(test)]
fn apply_richness_retained_energy_with_preset_limit(
    modes: &[HostPartial],
    richness: f32,
    retained_energy: f32,
    preset_limit: usize,
    richness_band_boost_max: f32,
) -> Vec<HostPartial> {
    let mut out = Vec::with_capacity(modes.len());
    apply_richness_retained_energy_with_preset_limit_into(
        modes,
        richness,
        retained_energy,
        preset_limit,
        richness_band_boost_max,
        &mut out,
    );
    out
}

/// Allocation-free form: writes into `out` (cleared first).
fn apply_richness_retained_energy_with_preset_limit_into(
    modes: &[HostPartial],
    richness: f32,
    retained_energy: f32,
    preset_limit: usize,
    richness_band_boost_max: f32,
    out: &mut Vec<HostPartial>,
) {
    out.clear();
    let amount = (richness / RICHNESS_PERCENT).clamp(-1.0, 1.0);
    if amount.abs() < 1.0e-6 {
        out.extend_from_slice(modes);
        return;
    }
    let target_gain = modes.iter().map(|mode| mode.gain).sum::<f32>();
    for mode in modes {
        let mut mode = *mode;
        let scale = richness_scale(mode.partial, amount, preset_limit, richness_band_boost_max);
        mode.gain *= scale;
        mode.osc_amp *= scale;
        out.push(mode);
    }

    if amount < 0.0 {
        let retained_energy = retained_energy.clamp(0.0, 1.0);
        let damped_gain = out.iter().map(|mode| mode.gain).sum::<f32>();
        let lost_gain = (target_gain - damped_gain).max(0.0);
        normalize_host_gain(out, damped_gain + lost_gain * retained_energy);
    }
    sort_by_freq_stable(out);
}

fn normalize_host_gain(modes: &mut [HostPartial], target_gain: f32) {
    let gain = modes.iter().map(|mode| mode.gain).sum::<f32>();
    if gain <= 1.0e-9 || target_gain <= 1.0e-9 {
        return;
    }
    let scale = target_gain / gain;
    for mode in modes {
        mode.gain *= scale;
    }
}

fn richness_scale(
    partial: usize,
    amount: f32,
    preset_limit: usize,
    richness_band_boost_max: f32,
) -> f32 {
    let prime = max_prime_factor(partial);
    if prime <= 2 {
        return 1.0;
    }
    if amount < 0.0 {
        return 1.0 - smoothstep((-amount).clamp(0.0, 1.0));
    }
    if prime > preset_limit {
        return 1.0;
    }

    let activation = richness_prime_band_activation(prime, amount, preset_limit);
    let emphasis = (prime_rank(prime) as f32 - 1.0).max(0.0);
    // The highest band's rank emphasis is 4, so it receives the whole boost.
    1.0 + richness_band_boost_max * emphasis * activation / 4.0
}

fn richness_prime_band_activation(prime: usize, amount: f32, preset_limit: usize) -> f32 {
    let prime = max_prime_factor(prime);
    if prime <= 2 {
        return 1.0;
    }
    // The bands within the preset's prime limit, counted without allocating
    // (this runs per partial on the live retune lane — RT-003).
    const BANDS: [usize; 4] = [3, 5, 7, 11];
    let mut available = 0usize;
    let mut band = None;
    for band_prime in BANDS {
        if band_prime <= preset_limit {
            if band_prime == prime {
                band = Some(available);
            }
            available += 1;
        }
    }
    let Some(band) = band else {
        return 0.0;
    };
    let stage_width = 1.0 / available.max(1) as f32;
    let start = band as f32 * stage_width;
    smoothstep(((amount - start) / stage_width).clamp(0.0, 1.0))
}

fn smoothstep(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn expand_doppelgangers_with_activity(
    modes: &[HostPartial],
    width_erb_fraction: f32,
    pair_energy: f32,
    sr_hz: f32,
    max_modes: usize,
    host_shimmer_activity: f32,
    dop_shimmer_activity: f32,
    dop_jitter_activity: f32,
    parameters: &ArousalParameters,
) -> Vec<HostPartial> {
    let mut out = Vec::with_capacity(max_modes.min(modes.len() * 3));
    expand_doppelgangers_with_activity_into(
        modes,
        width_erb_fraction,
        pair_energy,
        sr_hz,
        max_modes,
        host_shimmer_activity,
        dop_shimmer_activity,
        dop_jitter_activity,
        parameters,
        &mut out,
    );
    out
}

/// Allocation-free form: writes into `out` (cleared first; at most
/// `max_modes` entries).
#[allow(clippy::too_many_arguments)]
fn expand_doppelgangers_with_activity_into(
    modes: &[HostPartial],
    width_erb_fraction: f32,
    pair_energy: f32,
    sr_hz: f32,
    max_modes: usize,
    host_shimmer_activity: f32,
    dop_shimmer_activity: f32,
    dop_jitter_activity: f32,
    parameters: &ArousalParameters,
    out: &mut Vec<HostPartial>,
) {
    out.clear();
    let pair_energy = pair_energy.clamp(0.0, parameters.doppelganger_pair_energy_ceiling);
    let width_erb_fraction =
        width_erb_fraction.clamp(0.0, parameters.doppelganger_width_erb_fraction_max);
    if pair_energy <= 0.0 || width_erb_fraction <= 0.0 {
        out.extend_from_slice(modes);
        return;
    }
    let doppel_gate = (pair_energy / parameters.doppelganger_pair_energy_max)
        .max(width_erb_fraction / parameters.doppelganger_width_erb_fraction_max)
        .clamp(0.0, 1.0);
    let host_shimmer_depth =
        parameters.host_shimmer_depth * host_shimmer_activity.clamp(0.0, 1.0) * doppel_gate;
    let dop_shimmer_depth = parameters.doppelganger_shimmer_depth
        * dop_shimmer_activity.clamp(0.0, 1.0)
        * doppel_gate;
    let dop_jitter_depth = parameters.doppelganger_jitter_depth
        * dop_jitter_activity.clamp(0.0, 1.0)
        * doppel_gate;
    let nyquist = sr_hz * 0.5;
    for mode in modes {
        out.push(mode.with_host_shimmer(host_shimmer_depth, parameters.host_shimmer_rate_hz));
        if out.len() >= max_modes {
            break;
        }
    }
    if out.len() >= max_modes {
        sort_by_freq_stable(out);
        return;
    }
    for mode in modes {
        let offset = glasberg_moore_erb_hz(mode.freq_hz) * width_erb_fraction;
        let flanker_gain = mode.gain * pair_energy;
        let flat = mode.freq_hz - offset;
        if flat > 0.0 && out.len() < max_modes {
            out.push(
                HostPartial {
                    freq_hz: flat,
                    gain: flanker_gain,
                    osc_amp: mode.osc_amp * pair_energy,
                    ..*mode
                }
                .with_dop_activity(
                    1,
                    dop_shimmer_depth,
                    parameters.doppelganger_shimmer_rate_hz,
                    dop_jitter_depth,
                    parameters.doppelganger_jitter_rate_hz,
                ),
            );
        }
        let sharp = mode.freq_hz + offset;
        if sharp < nyquist && out.len() < max_modes {
            out.push(
                HostPartial {
                    freq_hz: sharp,
                    gain: flanker_gain,
                    osc_amp: mode.osc_amp * pair_energy,
                    ..*mode
                }
                .with_dop_activity(
                    2,
                    dop_shimmer_depth,
                    parameters.doppelganger_shimmer_rate_hz,
                    dop_jitter_depth,
                    parameters.doppelganger_jitter_rate_hz,
                ),
            );
        }
    }
    sort_by_freq_stable(out);
}

fn prime_rank(prime: usize) -> usize {
    match prime {
        2 => 1,
        3 => 2,
        5 => 3,
        7 => 4,
        11 => 5,
        _ => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF_A_SYNTONIC_COMMA: f64 = 10.753_144_782;

    #[test]
    fn a_tuning_refuses_each_out_of_range_number_with_its_own_detail() {
        let refused = |period: f64, generator: f64, reference: f64, x: f32, y: f32| {
            DtTuning::new(period, generator, reference, x, y).unwrap_err().to_string()
        };
        assert_eq!(refused(0.0, 700.0, 293.66, 50.0, 0.0), "period width must be finite and positive");
        assert_eq!(refused(1200.0, -1.0, 293.66, 50.0, 0.0), "generator width must be finite and nonnegative");
        assert_eq!(refused(1200.0, 700.0, f64::NAN, 50.0, 0.0), "reference frequency must be finite and positive");
        assert_eq!(
            refused(1200.0, 700.0, 293.66, 101.0, 0.0),
            "Tone Diamond coordinate is non-finite or outside its range"
        );
        assert_eq!(refused(1200.0, 700.0, 293.66, 10.0, 80.0), "Tone Diamond point lies outside the diamond");
        let reason = |period: f64, generator: f64, reference: f64, x: f32, y: f32| {
            DtTuning::new(period, generator, reference, x, y).unwrap_err()
        };
        assert_eq!(reason(0.0, 700.0, 293.66, 50.0, 0.0), DtTuningError::PeriodNotPositive { value: 0.0 });
        assert_eq!(reason(1200.0, -1.0, 293.66, 50.0, 0.0), DtTuningError::GeneratorNegative { value: -1.0 });
        assert_eq!(
            reason(1200.0, 700.0, 293.66, 101.0, 0.0),
            DtTuningError::ToneDiamondOutOfRange { name: "x", value: 101.0, min: 0.0, max: 100.0 }
        );
        assert_eq!(
            reason(1200.0, 700.0, 293.66, 50.0, -101.0),
            DtTuningError::ToneDiamondOutOfRange { name: "y", value: -101.0, min: -100.0, max: 100.0 }
        );
        assert_eq!(
            reason(1200.0, 700.0, 293.66, 10.0, 80.0),
            DtTuningError::ToneDiamondOutsideDiamond { x: 10.0, y: 80.0 }
        );
        assert_eq!(reason(0.0, 700.0, 293.66, 50.0, 0.0).detail(), "period width must be finite and positive");
        let tuning = DtTuning::new(1200.0, 0.0, 293.66, 50.0, 100.0).expect("the diamond's top vertex");
        assert_eq!(
            (tuning.period_cents(), tuning.generator_cents(), tuning.reference_tone_hz()),
            (1200.0, 0.0, 293.66)
        );
        assert_eq!((tuning.tone_diamond_x(), tuning.tone_diamond_y()), (50.0, 100.0));
    }

    #[test]
    fn a_tuning_reads_its_tone_diamond_point_through_the_one_formula() {
        let tuning = DtTuning::new(1200.0, 700.0, 293.66, 51.798_561, -43.0).unwrap();
        let controls = tuning.controls();
        assert_eq!(controls, ToneDiamondControls::from_point(51.798_561, -43.0));
        assert!((controls.lambda - 0.302_985_6).abs() < 1e-6);
        assert!((controls.gamma + 0.43).abs() < 1e-6);
    }

    #[test]
    fn a_note_has_one_frequency_by_index_or_by_lattice_position() {
        let tuning = DtTuning::new(1200.0, 700.0, 440.0, 100.0, 0.0).unwrap();
        let map = Dtf0JiMap::default();
        let note = 69;
        let (j, k) = dtf0_jk_pair_2032(note).unwrap();
        let by_index = dtf0_frequency(note, &tuning, &map).unwrap();
        let by_position = lattice_frequency(j, k, &tuning, &map);
        assert_eq!(by_index.f0_hz, by_position.f0_hz);
        assert_eq!(by_position.regular_cents, f64::from(j) * 1200.0 + f64::from(k) * 700.0);
        let outside = dtf0_frequency(u16::MAX, &tuning, &map).unwrap_err();
        assert_eq!(outside, Dtf0NoteOutsideTable { note: u16::MAX });
        assert_eq!(outside.to_string(), "DTf0 note 65535 is outside 2032 jkArray");
    }

    #[test]
    fn syntonic_pitches_are_midpoints_of_the_two_simplest_ratios() {
        let map = Dtf0JiMap::from_prime_map([1, 1, 0], [0, 1, 4]).unwrap();
        // One generator up: 3/2 and 40/27 are the two simplest, on both sides.
        let fifth = 1200.0 * (1.5_f64.log2() + (40.0_f64 / 27.0).log2()) / 2.0;
        assert!((map.lookup(Dtf0JiSide::Top, 0, 1).unwrap() - fifth).abs() < 1.0e-9);
        assert!((map.lookup(Dtf0JiSide::Bottom, 0, 1).unwrap() - fifth).abs() < 1.0e-9);
        // The reference itself: 1/1 is simplest, and 81/80 and 80/81 tie for
        // second, so the top side takes the lower pitch and the bottom the higher.
        assert!((map.lookup(Dtf0JiSide::Top, 0, 0).unwrap() + HALF_A_SYNTONIC_COMMA).abs() < 1.0e-6);
        assert!(
            (map.lookup(Dtf0JiSide::Bottom, 0, 0).unwrap() - HALF_A_SYNTONIC_COMMA).abs() < 1.0e-6
        );
        // A period is the same on both sides and is exactly one period wide.
        let low = map.lookup(Dtf0JiSide::Top, 0, 1).unwrap();
        let high = map.lookup(Dtf0JiSide::Top, 1, 1).unwrap();
        assert!((high - low - 1200.0).abs() < 1.0e-9);
    }

    #[test]
    fn a_position_no_ratio_reaches_has_no_pitch() {
        // Two periods to the prime 2: an odd number of periods is no ratio.
        let map = Dtf0JiMap::from_prime_map([2, 2, 0], [0, 2, 8]).unwrap();
        assert!(map.lookup(Dtf0JiSide::Top, 1, 0).is_none());
        assert!(map.lookup(Dtf0JiSide::Top, 2, 0).is_some());
    }

    #[test]
    fn a_prime_map_that_is_no_temperament_is_refused() {
        assert_eq!(
            Dtf0JiMap::from_prime_map([1, 1, 0], [2, 2, 0]).unwrap_err(),
            Dtf0JiMapError::PrimeMapRowsDependent
        );
        assert_eq!(
            Dtf0JiMap::from_prime_map([0, 0, 0], [0, 1, 4]).unwrap_err(),
            Dtf0JiMapError::PrimeMapRowsDependent
        );
        let comma = Dtf0JiMap::from_prime_map([0, 1, 0], [0, 0, 1]).unwrap_err();
        assert_eq!(comma, Dtf0JiMapError::PrimeMapCommaWithoutThreeOrFive);
        assert_eq!(comma.to_string(), "a prime map's comma must involve the prime 3 or the prime 5");
    }

    #[test]
    fn the_reverse_lookup_returns_the_lowest_note_at_each_coordinate() {
        let mut note = 0_u16;
        while let Some((j, k)) = dtf0_jk_pair_2032(note) {
            let found = dtf0_note_for_jk_2032(j, k).expect("every table coordinate is found");
            assert!(found <= note);
            assert_eq!(dtf0_jk_pair_2032(found), Some((j, k)));
            note += 1;
        }
        assert_eq!(usize::from(note), DTF0_JK_ARRAY_2032.len());
        assert_eq!(dtf0_note_for_jk_2032(i16::MAX, i16::MAX), None);
    }

    fn host_modes() -> Vec<HostPartial> {
        vec![
            HostPartial {
                freq_hz: 220.0,
                gain: 1.0,
                rate_hz: 2.0,
                osc_amp: 2.0,
                partial: 1,
                ..HostPartial::silent()
            },
            HostPartial {
                freq_hz: 440.0,
                gain: 0.5,
                rate_hz: 3.0,
                osc_amp: 1.0,
                partial: 2,
                ..HostPartial::silent()
            },
            HostPartial {
                freq_hz: 660.0,
                gain: 0.25,
                rate_hz: 4.0,
                osc_amp: 2.0 / 3.0,
                partial: 3,
                ..HostPartial::silent()
            },
            HostPartial {
                freq_hz: 1100.0,
                gain: 0.125,
                rate_hz: 5.0,
                osc_amp: 0.4,
                partial: 5,
                ..HostPartial::silent()
            },
            HostPartial {
                freq_hz: 1540.0,
                gain: 0.0625,
                rate_hz: 6.0,
                osc_amp: 2.0 / 7.0,
                partial: 7,
                ..HostPartial::silent()
            },
            HostPartial {
                freq_hz: 2420.0,
                gain: 0.03125,
                rate_hz: 7.0,
                osc_amp: 2.0 / 11.0,
                partial: 11,
                ..HostPartial::silent()
            },
        ]
    }

    /// The numbers the library sounds state for Arousal.
    fn arousal_parameters() -> ArousalParameters {
        ArousalParameters {
            richness_band_boost_max: 4.0,
            doppelganger_width_erb_fraction_max: 0.35,
            doppelganger_width_exponent: 1.5,
            doppelganger_pair_energy_max: 0.80,
            doppelganger_pair_energy_ceiling: 0.95,
            brightness_offset_max: -120.0,
            brightness_tilt_divisor: 50.0,
            brightness_tilt_exponent: 0.35,
            master_gain_db_max: 6.0,
            host_shimmer_depth: 0.85,
            host_shimmer_rate_hz: 4.1,
            doppelganger_shimmer_depth: 0.90,
            doppelganger_shimmer_rate_hz: 5.3,
            doppelganger_jitter_depth: 0.18,
            doppelganger_jitter_rate_hz: 6.7,
        }
    }

    fn gain_for_partial(modes: &[HostPartial], partial: usize) -> f32 {
        modes
            .iter()
            .find(|mode| mode.partial == partial)
            .map(|mode| mode.gain)
            .unwrap_or(0.0)
    }

    #[test]
    fn arousal_spine_at_zero_is_dry() {
        let parameters = arousal_parameters();
        let spine = arousal_spine(0.0, &parameters);
        assert_eq!(spine.richness, 0.0);
        assert_eq!(spine.doppel_width_erb_fraction, 0.0);
        assert_eq!(spine.doppel_pair_energy, 0.0);
        assert!((arousal_master_gain_multiplier(0.0, &parameters) - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn glasberg_moore_erb_fixture_matches_perception_model() {
        assert!((glasberg_moore_erb_hz(1000.0) - 132.639).abs() < 1.0e-3);
    }

    #[test]
    fn richness_identity_and_extremes_are_ordered() {
        let modes = host_modes();
        assert_eq!(apply_richness_retained_energy(&modes, 0.0, 1.0, 4.0), modes);
        let thin = apply_richness_retained_energy(&modes, -100.0, 1.0, 4.0);
        assert_eq!(thin.len(), modes.len());
        let rich = apply_richness_retained_energy(&modes, 100.0, 1.0, 4.0);
        assert_eq!(rich.len(), modes.len());
        let original_ratio = modes
            .iter()
            .find(|mode| mode.partial == 5)
            .expect("partial 5")
            .gain
            / modes
                .iter()
                .find(|mode| mode.partial == 1)
                .expect("partial 1")
                .gain;
        let rich_ratio = rich
            .iter()
            .find(|mode| mode.partial == 5)
            .expect("rich partial 5")
            .gain
            / rich
                .iter()
                .find(|mode| mode.partial == 1)
                .expect("rich partial 1")
                .gain;
        assert!(rich_ratio > original_ratio);
        let thin_ratio = thin
            .iter()
            .find(|mode| mode.partial == 5)
            .expect("thin partial 5")
            .gain
            / thin
                .iter()
                .find(|mode| mode.partial == 1)
                .expect("thin partial 1")
                .gain;
        assert!(thin_ratio < original_ratio);
    }

    #[test]
    fn negative_richness_retained_energy_controls_how_much_damped_energy_returns() {
        let modes = host_modes();
        let original_gain = modes.iter().map(|mode| mode.gain).sum::<f32>();
        let none = apply_richness_retained_energy(&modes, -100.0, 0.0, 4.0);
        let some = apply_richness_retained_energy(&modes, -100.0, 0.65, 4.0);
        let all = apply_richness_retained_energy(&modes, -100.0, 1.0, 4.0);
        let none_gain = none.iter().map(|mode| mode.gain).sum::<f32>();
        let some_gain = some.iter().map(|mode| mode.gain).sum::<f32>();
        let all_gain = all.iter().map(|mode| mode.gain).sum::<f32>();

        assert!(none_gain < some_gain);
        assert!(some_gain < all_gain);
        assert!((all_gain - original_gain).abs() < 1.0e-5);
        assert!((some_gain - (none_gain + (original_gain - none_gain) * 0.65)).abs() < 1.0e-5);
    }

    #[test]
    fn positive_richness_enters_prime_bands_in_order() {
        let modes = host_modes();
        let early = apply_richness_retained_energy_with_preset_limit(&modes, 10.0, 0.65, 11, 4.0);
        let mid = apply_richness_retained_energy_with_preset_limit(&modes, 40.0, 0.65, 11, 4.0);
        let late = apply_richness_retained_energy_with_preset_limit(&modes, 70.0, 0.65, 11, 4.0);
        let full = apply_richness_retained_energy_with_preset_limit(&modes, 100.0, 0.65, 11, 4.0);

        assert!(gain_for_partial(&early, 3) > gain_for_partial(&modes, 3));
        assert_eq!(gain_for_partial(&early, 5), gain_for_partial(&modes, 5));
        assert_eq!(gain_for_partial(&mid, 7), gain_for_partial(&modes, 7));
        assert_eq!(gain_for_partial(&late, 11), gain_for_partial(&modes, 11));
        assert!(gain_for_partial(&mid, 5) > gain_for_partial(&modes, 5));
        assert!(gain_for_partial(&late, 7) > gain_for_partial(&modes, 7));
        assert!(gain_for_partial(&full, 11) > gain_for_partial(&modes, 11));
    }

    #[test]
    fn five_limit_richness_remaps_travel_to_available_prime_bands() {
        let modes = host_modes();
        let early = apply_richness_retained_energy_with_preset_limit(&modes, 25.0, 0.65, 5, 4.0);
        let late = apply_richness_retained_energy_with_preset_limit(&modes, 75.0, 0.65, 5, 4.0);

        assert!(gain_for_partial(&early, 3) > gain_for_partial(&modes, 3));
        assert_eq!(gain_for_partial(&early, 5), gain_for_partial(&modes, 5));
        assert!(gain_for_partial(&late, 5) > gain_for_partial(&modes, 5));
        assert_eq!(gain_for_partial(&late, 7), gain_for_partial(&modes, 7));
        assert_eq!(gain_for_partial(&late, 11), gain_for_partial(&modes, 11));
    }

    #[test]
    fn positive_richness_boosts_are_bounded_against_fundamental_takeover() {
        let modes = host_modes();
        let rich = apply_richness_retained_energy_with_preset_limit(&modes, 100.0, 0.65, 11, 4.0);

        for partial in [3, 5, 7, 11] {
            let original = gain_for_partial(&modes, partial);
            let boosted = gain_for_partial(&rich, partial);
            assert!(
                boosted <= original * 5.0 + 1.0e-6,
                "partial {partial} boost should stay bounded, original={original}, boosted={boosted}"
            );
        }
    }

    #[test]
    fn negative_richness_thins_to_two_limit_skeleton() {
        let modes = host_modes();
        let thin = apply_richness_retained_energy_with_preset_limit(&modes, -100.0, 0.0, 11, 4.0);

        assert!(gain_for_partial(&thin, 1) > 0.0);
        assert!(gain_for_partial(&thin, 2) > 0.0);
        assert_eq!(gain_for_partial(&thin, 3), 0.0);
        assert_eq!(gain_for_partial(&thin, 5), 0.0);
        assert_eq!(gain_for_partial(&thin, 7), 0.0);
        assert_eq!(gain_for_partial(&thin, 11), 0.0);
    }

    #[cfg(feature = "reference-2032-tables")]
    #[test]
    fn temperament_text_loader_rejects_non_finite_and_duplicate_cents() {
        // The JSON loader (dtf0_entries_to_map) hard-rejects both of these
        // malformations; the 2032-text loader must enforce the same integrity
        // rules for the same Dtf0JiMap type, or dtf0_frequency returns
        // Ok(NaN) despite its own finiteness validation.
        let nan = "\"Top_nPer_nGen 0 0\", nan;";
        assert_eq!(
            Dtf0JiMap::from_2032_temperament_str(nan).unwrap_err(),
            "DTf0 top entry (0, 0) has non-finite cents",
            "non-finite cents must be rejected"
        );
        let dup = "\"Top_nPer_nGen 3 -2\", 45.0;\n\"Top_nPer_nGen 3 -2\", 46.0;";
        assert_eq!(
            Dtf0JiMap::from_2032_temperament_str(dup).unwrap_err(),
            "DTf0 top table repeats coordinate (3, -2)",
            "duplicate coordinate must be rejected"
        );
        assert_eq!(
            Dtf0JiMap::from_2032_temperament_str("").unwrap_err(),
            "2032 temperament file did not contain Top/Bot_nPer_nGen tables"
        );
    }

    #[test]
    fn decay_rates_stay_finite_and_uninverted_for_out_of_range_material() {
        // resonator.material's documented 2032 range is [0, 200] (melo-api
        // LiveParamDescriptor), but a directly-loaded preset bypasses the live
        // setter's clamp. A negative material inverts the decay power law
        // (low partials die instantly, high partials ring on) and an extreme
        // one overflows rate_hz to infinity - both must clamp away.
        let n_period = vec![Some(0); 64];
        let n_generator = vec![Some(0); 64];
        let inputs = |material: f32| StringModeInputs {
            lambda: 0.0,
            period_cents: 1200.0,
            generator_cents: 700.0,
            prime_limit: 0,
            pluck_position: 92.0,
            pluck_size: 86.0,
            brightness: 0.0,
            arousal: None,
            material: material,
            decay: 100.0,
            n_period: &n_period,
            n_generator: &n_generator,
        };
        let inverted = string_host_partials(inputs(-400.0), 100.0, 16, 48_000.0);
        assert!(inverted.len() >= 2, "need at least two partials to compare");
        for pair in inverted.windows(2) {
            assert!(
                pair[1].rate_hz.is_finite(),
                "decay rate overflowed for partial {}",
                pair[1].partial
            );
            assert!(
                pair[1].rate_hz >= pair[0].rate_hz * 0.999,
                "decay inverted: partial {} at {} Hz decays at {} while partial {} at {} Hz decays at {}",
                pair[0].partial,
                pair[0].freq_hz,
                pair[0].rate_hz,
                pair[1].partial,
                pair[1].freq_hz,
                pair[1].rate_hz
            );
        }
        let overflowed = string_host_partials(inputs(-5000.0), 100.0, 16, 48_000.0);
        assert!(overflowed.iter().all(|mode| mode.rate_hz.is_finite()));
    }

    #[test]
    fn positive_richness_keeps_five_limit_preset_in_five_limit_basis() {
        let n_period = vec![Some(0); 64];
        let n_generator = vec![Some(0); 64];
        let dry = string_host_partials(
            StringModeInputs {
                lambda: 0.0,
                period_cents: 1200.0,
                generator_cents: 700.0,
                prime_limit: 0,
                pluck_position: 92.0,
                pluck_size: 86.0,
                brightness: 0.0,
                arousal: None,
                material: 149.0,
                decay: 200.0,
                n_period: &n_period,
                n_generator: &n_generator,
            },
            100.0,
            128,
            48_000.0,
        );
        assert!(dry.iter().all(|mode| max_prime_factor(mode.partial) <= 5));

        let rich = string_host_partials(
            StringModeInputs {
                lambda: 0.0,
                period_cents: 1200.0,
                generator_cents: 700.0,
                prime_limit: 0,
                pluck_position: 92.0,
                pluck_size: 86.0,
                brightness: 0.0,
                arousal: Some(ArousalPlacement {
                    parameters: arousal_parameters(),
                    arousal: None,
                    richness: 1.0,
                    doppelganger: 0.0,
                    brightness_offset: 0.0,
                    retained_energy: 0.65,
                    host_shimmer_activity: 0.0,
                    dop_shimmer_activity: 0.0,
                    dop_jitter_activity: 0.0,
                }),
                material: 149.0,
                decay: 200.0,
                n_period: &n_period,
                n_generator: &n_generator,
            },
            100.0,
            128,
            48_000.0,
        );
        assert!(rich.iter().all(|mode| max_prime_factor(mode.partial) <= 5));
        assert!(rich
            .iter()
            .any(|mode| mode.partial == 5 && mode.gain > gain_for_partial(&dry, 5)));
    }

    #[test]
    fn negative_richness_keeps_preset_prime_limit_basis() {
        let n_period = vec![Some(0); 64];
        let n_generator = vec![Some(0); 64];
        let thin = string_host_partials(
            StringModeInputs {
                lambda: 0.0,
                period_cents: 1200.0,
                generator_cents: 700.0,
                prime_limit: 0,
                pluck_position: 92.0,
                pluck_size: 86.0,
                brightness: 0.0,
                arousal: Some(ArousalPlacement {
                    parameters: arousal_parameters(),
                    arousal: None,
                    richness: -1.0,
                    doppelganger: 0.0,
                    brightness_offset: 0.0,
                    retained_energy: 0.65,
                    host_shimmer_activity: 0.0,
                    dop_shimmer_activity: 0.0,
                    dop_jitter_activity: 0.0,
                }),
                material: 149.0,
                decay: 200.0,
                n_period: &n_period,
                n_generator: &n_generator,
            },
            100.0,
            128,
            48_000.0,
        );

        assert!(thin.iter().all(|mode| max_prime_factor(mode.partial) <= 5));
        assert!(thin
            .iter()
            .all(|mode| max_prime_factor(mode.partial) <= 2 || mode.gain.abs() < 1.0e-6));
    }

    #[test]
    fn doppelgangers_are_positive_only_and_erb_scaled() {
        let modes = host_modes();
        assert_eq!(
            expand_doppelgangers_with_activity(
                &modes, 0.0, 0.35, 48_000.0, 128, 0.0, 0.0, 0.0,
                &arousal_parameters(),
            ),
            modes
        );
        let expanded = expand_doppelgangers_with_activity(
            &modes, 0.20, 0.35, 48_000.0, 128, 0.0, 0.0, 0.0,
            &arousal_parameters(),
        );
        assert_eq!(expanded.len(), modes.len() * 3);
        let offset = glasberg_moore_erb_hz(220.0) * 0.20;
        assert!(expanded
            .iter()
            .any(|mode| (mode.freq_hz - (220.0 - offset)).abs() < 1.0e-4));
        assert!(expanded
            .iter()
            .any(|mode| (mode.freq_hz - (220.0 + offset)).abs() < 1.0e-4));
        assert!(expanded.iter().any(|mode| {
            (mode.freq_hz - 220.0).abs() < 1.0e-4 && (mode.gain - 1.0).abs() < 1.0e-6
        }));
    }

    #[test]
    fn doppelgangers_preserve_host_partials() {
        let modes = host_modes();
        let expanded = expand_doppelgangers_with_activity(
            &modes, 0.20, 0.35, 48_000.0, modes.len() + 1, 0.0, 0.0, 0.0,
            &arousal_parameters(),
        );
        for mode in &modes {
            assert!(
                expanded
                    .iter()
                    .any(|expanded| expanded.partial == mode.partial
                        && (expanded.freq_hz - mode.freq_hz).abs() < 1.0e-4),
                "host partial {} should survive before flanker modes are added",
                mode.partial
            );
        }
    }

    #[test]
    fn arousal_doppelganger_activity_is_gated_and_zero_default_identity() {
        let modes = host_modes();
        let gated = expand_doppelgangers_with_activity(
            &modes, 0.0, 0.35, 48_000.0, 128, 1.0, 1.0, 1.0,
            &arousal_parameters(),
        );
        assert_eq!(gated, modes);
    }

    #[test]
    fn arousal_activity_is_identity_when_base_arousal_is_not_positive() {
        fn modes_for(arousal: f32, activity: bool) -> Vec<HostPartial> {
            let n_period = vec![Some(0); 64];
            let n_generator = vec![Some(0); 64];
            string_host_partials(
                StringModeInputs {
                    lambda: 0.0,
                    period_cents: 1200.0,
                    generator_cents: 700.0,
                    prime_limit: 2,
                    pluck_position: 92.0,
                    pluck_size: 86.0,
                    brightness: 0.0,
                    arousal: Some(ArousalPlacement {
                        parameters: arousal_parameters(),
                        arousal: Some(arousal),
                        richness: 0.0,
                        doppelganger: 0.0,
                        brightness_offset: 0.0,
                        retained_energy: 0.65,
                        host_shimmer_activity: if activity { 1.0 } else { 0.0 },
                        dop_shimmer_activity: if activity { 1.0 } else { 0.0 },
                        dop_jitter_activity: if activity { 1.0 } else { 0.0 },
                    }),
                    material: 149.0,
                    decay: 200.0,
                    n_period: &n_period,
                    n_generator: &n_generator,
                },
                100.0,
                128,
                48_000.0,
            )
        }

        for arousal in [-1.0, -0.5, 0.0] {
            assert_eq!(modes_for(arousal, true), modes_for(arousal, false));
        }
    }

    #[test]
    fn arousal_host_shimmer_sets_am_metadata_without_host_fm() {
        let modes = host_modes();
        let expanded = expand_doppelgangers_with_activity(
            &modes, 0.20, 0.35, 48_000.0, 128, 1.0, 0.0, 0.0,
            &arousal_parameters(),
        );
        let host = expanded
            .iter()
            .find(|mode| (mode.freq_hz - 220.0).abs() < 1.0e-4)
            .expect("host partial");
        assert_eq!(host.freq_hz, 220.0);
        assert!(host.shimmer_depth > 0.0);
        assert_eq!(host.jitter_depth, 0.0);
        let offset = glasberg_moore_erb_hz(220.0) * 0.20;
        let flanker = expanded
            .iter()
            .find(|mode| (mode.freq_hz - (220.0 + offset)).abs() < 1.0e-4)
            .expect("sharp flanker");
        assert_eq!(flanker.shimmer_depth, 0.0);
        assert_eq!(flanker.jitter_depth, 0.0);
    }

    #[test]
    fn arousal_doppelganger_flankers_receive_shimmer_and_jitter_not_hosts() {
        let modes = host_modes();
        let expanded = expand_doppelgangers_with_activity(
            &modes, 0.20, 0.35, 48_000.0, 128, 0.0, 1.0, 1.0,
            &arousal_parameters(),
        );
        let host = expanded
            .iter()
            .find(|mode| (mode.freq_hz - 220.0).abs() < 1.0e-4)
            .expect("host partial");
        assert_eq!(host.shimmer_depth, 0.0);
        assert_eq!(host.jitter_depth, 0.0);
        let offset = glasberg_moore_erb_hz(220.0) * 0.20;
        let flat = expanded
            .iter()
            .find(|mode| (mode.freq_hz - (220.0 - offset)).abs() < 1.0e-4)
            .expect("flat flanker");
        let sharp = expanded
            .iter()
            .find(|mode| (mode.freq_hz - (220.0 + offset)).abs() < 1.0e-4)
            .expect("sharp flanker");
        assert!(flat.shimmer_depth > 0.0);
        assert!(flat.jitter_depth > 0.0);
        assert!(sharp.shimmer_depth > 0.0);
        assert!(sharp.jitter_depth > 0.0);
        assert_ne!(flat.jitter_phase.to_bits(), sharp.jitter_phase.to_bits());
    }
}
