// SPDX-License-Identifier: MPL-2.0
//! Spelled initial references and derived relative reference projections.
//! Canonical pitch spelling belongs here, not in platform editors (NAM-001).

use crate::{LatticeDeltaV1, MeloStaffError, ReferenceError};
use serde::{Deserialize, Serialize};
use std::fmt;

fn invalid(reason: ReferenceError) -> MeloStaffError {
    MeloStaffError::Reference(reason)
}

/// Parse signed sums of named intervals, with optional integer multipliers.
/// The interval catalogue supplies every musical vector; arithmetic never uses cents.
pub fn parse_relative_interval(text: &str) -> Result<LatticeDeltaV1, MeloStaffError> {
    let text = text.trim();
    let mut rest = text;
    let mut total = (0_i64, 0_i64);
    let mut first = true;
    let syntax = || invalid(ReferenceError::IntervalUnreadable { text: text.to_owned() });
    while !rest.is_empty() {
        let sign = if let Some(tail) = rest.strip_prefix('-') {
            rest = tail.trim_start();
            -1_i64
        } else if let Some(tail) = rest.strip_prefix('+') {
            rest = tail.trim_start();
            1_i64
        } else if first {
            1_i64
        } else {
            return Err(syntax());
        };
        let end = rest.find(['+', '-']).unwrap_or(rest.len());
        let term = rest[..end].trim();
        let (coefficient, label) = if let Some((coefficient, label)) = term.split_once('*') {
            let coefficient = coefficient.trim();
            if coefficient.is_empty() || !coefficient.bytes().all(|ch| ch.is_ascii_digit()) {
                return Err(syntax());
            }
            (
                coefficient.parse::<i64>().map_err(|_| syntax())?,
                label.trim(),
            )
        } else {
            (1, term)
        };
        let vector = melo_intervals::Interval::from_label(label)
            .ok_or_else(syntax)?
            .vector();
        let coefficient = coefficient.checked_mul(sign).ok_or_else(syntax)?;
        total.0 = coefficient
            .checked_mul(i64::from(vector.nPer))
            .and_then(|term| total.0.checked_add(term))
            .ok_or_else(syntax)?;
        total.1 = coefficient
            .checked_mul(i64::from(vector.nGen))
            .and_then(|term| total.1.checked_add(term))
            .ok_or_else(syntax)?;
        rest = rest[end..].trim_start();
        first = false;
    }
    if first {
        return Err(syntax());
    }
    Ok(LatticeDeltaV1 {
        n_per: i32::try_from(total.0).map_err(|_| syntax())?,
        n_gen: i32::try_from(total.1).map_err(|_| syntax())?,
    })
}

/// An editable expression preserving every signed lattice vector exactly.
pub fn relative_interval_text(interval: LatticeDeltaV1) -> String {
    for name in melo_intervals::ALL_INTERVAL_NAMES {
        let vector = name.vector();
        if (interval.n_per, interval.n_gen) == (vector.nPer, vector.nGen) {
            return name.label().to_owned();
        }
        if (i64::from(interval.n_per), i64::from(interval.n_gen))
            == (-i64::from(vector.nPer), -i64::from(vector.nGen))
        {
            return format!("-{}", name.label());
        }
    }
    let mut result = String::new();
    for (coefficient, label) in [(interval.n_per, "P8"), (interval.n_gen, "M5")] {
        if coefficient == 0 {
            continue;
        }
        if !result.is_empty() {
            result.push_str(if coefficient < 0 { " - " } else { " + " });
        } else if coefficient < 0 {
            result.push('-');
        }
        let magnitude = i64::from(coefficient).abs();
        if magnitude != 1 {
            result.push_str(&format!("{magnitude}*"));
        }
        result.push_str(label);
    }
    result
}

/// Conventional pitch-class spelling and octave; middle C = C4.
/// The keyboard/frequency projection is derived, never a stored identity.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
// Reading one from JSON checks only its shape; `CheckAfterReading` checks
// its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpelledPitch {
    step: char,
    alter: i32,
    octave: i32,
}

/// A value `melo-api` reads from JSON in two steps: reading checks only the
/// shape (the fields, their types, no unknown field), and then
/// `check_after_reading` checks each value inside it, in document order, and
/// normalizes each score time. A refused value is reported as
/// [`MeloStaffError::InDocument`], with `path` naming where the value sits in
/// the document read (for example `reference_timeline.initial` or
/// `tunings[2].at`; empty for the document itself). Reading and checking
/// together refuse exactly what reading alone refused when it checked values
/// as it went.
pub trait CheckAfterReading: Sized {
    /// Checks every value inside `self`, which sits at `path` in the document.
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError>;
}

/// `path` followed by the field `key`.
pub(crate) fn path_field(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

/// A refusal of the value at `path`.
pub(crate) fn refused_at(path: &str, error: MeloStaffError) -> MeloStaffError {
    MeloStaffError::InDocument { path: path.to_owned(), error: Box::new(error) }
}

impl<T: CheckAfterReading> CheckAfterReading for Vec<T> {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        self.into_iter()
            .enumerate()
            .map(|(index, item)| item.check_after_reading(&format!("{path}[{index}]")))
            .collect()
    }
}

impl CheckAfterReading for SpelledPitch {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        self.validate().map_err(|error| refused_at(path, error))?;
        Ok(self)
    }
}

impl SpelledPitch {
    pub fn components(self) -> (char, i32, i32) {
        (self.step, self.alter, self.octave)
    }
    /// The Reference Pitch of a new staff: the universal default
    /// `melo_defaults::NEW_STAFF_REFERENCE_PITCH` (`KERN-009`).
    pub(crate) fn new_staff_default() -> Result<Self, MeloStaffError> {
        let pitch = melo_defaults::NEW_STAFF_REFERENCE_PITCH;
        Self::new(pitch.step, pitch.alter, pitch.octave)
    }
    pub fn new(step: char, alter: i32, octave: i32) -> Result<Self, MeloStaffError> {
        let pitch = Self {
            step,
            alter,
            octave,
        };
        pitch.validate()?;
        Ok(pitch)
    }

    pub fn validate(self) -> Result<(), MeloStaffError> {
        if !matches!(self.step, 'A'..='G') || !(-2..=2).contains(&self.alter) {
            return Err(invalid(ReferenceError::PitchSpelling { step: self.step, alter: self.alter }));
        }
        let frequency = self.frequency_hz();
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err(invalid(ReferenceError::PitchOctaveNoFrequency { octave: self.octave }));
        }
        Ok(())
    }

    /// Test-only shorthand that builds a pitch name from text such as `"C#4"`
    /// or `"D♭4"`. Reading what a person types is the Score's own rule
    /// (`KERN-012`); the Kernel reads no typed text.
    #[cfg(test)]
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut chars = text.trim().chars();
        let step = chars.next().ok_or("empty pitch name")?.to_ascii_uppercase();
        let rest = chars.as_str();
        let split = rest.find(|ch: char| ch == '-' || ch.is_ascii_digit()).ok_or("no octave")?;
        let (accidental, octave) = rest.split_at(split);
        let alter = match accidental {
            "" | "♮" => 0,
            "#" | "♯" => 1,
            "b" | "♭" => -1,
            "##" | "♯♯" | "x" | "𝄪" => 2,
            "bb" | "♭♭" | "𝄫" => -2,
            _ => return Err(format!("unreadable accidental {accidental:?}")),
        };
        let octave = octave.parse::<i32>().map_err(|error| error.to_string())?;
        Self::new(step, alter, octave).map_err(|error| error.to_string())
    }

    /// Conventional spelling mapped onto the syntonic lattice relative to A4.
    /// i64 intermediates protect arbitrary deserialized octave values.
    pub fn lattice_from_a4(self) -> (i64, i64) {
        let (period, generator) = match self.step {
            'F' => (2, -4),
            'C' => (1, -3),
            'G' => (1, -2),
            'D' => (0, -1),
            'A' => (0, 0),
            'E' => (-1, 1),
            'B' => (-1, 2),
            _ => return (0, 0), // validate rejects unknown letters before use.
        };
        (
            period + i64::from(self.octave) - 4 - 4 * i64::from(self.alter),
            generator + 7 * i64::from(self.alter),
        )
    }

    /// The lattice displacement from this pitch name to `to`: the whole
    /// periods and generators that lead from one to the other. C4 to G4 is
    /// `(0, 1)`; C4 to D4 is `(-1, 2)`. No playability limit applies; both
    /// names are already valid pitch names.
    pub fn displacement_to(self, to: SpelledPitch) -> Result<LatticeDeltaV1, MeloStaffError> {
        let (from_period, from_generator) = self.lattice_from_a4();
        let (to_period, to_generator) = to.lattice_from_a4();
        let coordinate = |name: &'static str, value: i64| {
            i32::try_from(value)
                .map_err(|_| invalid(ReferenceError::PitchDisplacementOutOfRange { name, value }))
        };
        Ok(LatticeDeltaV1 {
            n_per: coordinate("n_per", to_period - from_period)?,
            n_gen: coordinate("n_gen", to_generator - from_generator)?,
        })
    }

    pub fn from_lattice_from_a4((period, generator): (i64, i64)) -> Result<Self, MeloStaffError> {
        let index = (generator + 4).rem_euclid(7);
        let step = ['F', 'C', 'G', 'D', 'A', 'E', 'B'][index as usize];
        let alter = (generator + 4).div_euclid(7);
        let natural_period = [2, 1, 1, 0, 0, -1, -1][index as usize];
        let octave = period - natural_period + 4 + 4 * alter;
        Self::new(
            step,
            i32::try_from(alter)
                .map_err(|_| invalid(ReferenceError::SpelledAlterationOutOfRange { value: alter }))?,
            i32::try_from(octave)
                .map_err(|_| invalid(ReferenceError::SpelledOctaveOutOfRange { value: octave }))?,
        )
    }

    pub fn frequency_hz(self) -> f64 {
        melo_defaults::CONCERT_PITCH_A4_HZ * 2.0_f64.powf(self.cents_from_a4() / 1200.0)
    }

    fn cents_from_a4(self) -> f64 {
        let (period, generator) = self.lattice_from_a4();
        // Conventional input boundary only; relative music uses active tuning.
        period as f64 * 1200.0 + generator as f64 * 700.0
    }
}

impl fmt::Display for SpelledPitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let accidental = match self.alter {
            -2 => "𝄫",
            -1 => "♭",
            0 => "",
            1 => "♯",
            2 => "𝄪",
            _ => return Err(fmt::Error),
        };
        write!(f, "{}{accidental}{}", self.step, self.octave)
    }
}

/// Disposable resolver output. Deliberately has no serialization contract.
/// The canonical timeline, not these computed fields, owns authored events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReferenceProjection {
    initial: SpelledPitch,
    displacement: LatticeDeltaV1,
    cents: f64,
}

impl ReferenceProjection {
    /// Exact identity for comparing analytical contexts. This read-only result
    /// retains the unbounded displacement; equal sound never folds the path.
    /// Persist the authored ReferenceTimeline, never this derived projection.
    pub fn structural_identity(&self) -> (SpelledPitch, LatticeDeltaV1) {
        (self.initial, self.displacement)
    }

    pub(crate) fn new(initial: SpelledPitch) -> Self {
        Self {
            initial,
            displacement: LatticeDeltaV1 { n_per: 0, n_gen: 0 },
            cents: 0.0,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_initial(&mut self, initial: SpelledPitch) {
        self.initial = initial;
    }
    pub(crate) fn displacement(&self) -> LatticeDeltaV1 {
        self.displacement
    }

    pub(crate) fn initial(&self) -> SpelledPitch {
        self.initial
    }
    pub(crate) fn frequency_hz(&self) -> f64 {
        melo_defaults::CONCERT_PITCH_A4_HZ * 2.0_f64.powf((self.initial.cents_from_a4() + self.cents) / 1200.0)
    }

    pub(crate) fn advance(
        &mut self,
        delta: LatticeDeltaV1,
        generator_cents: f64,
        period_cents: f64,
    ) -> Result<(), MeloStaffError> {
        if !generator_cents.is_finite() || !period_cents.is_finite() || period_cents <= 0.0 {
            return Err(invalid(ReferenceError::CurrentTuningInvalid { generator_cents, period_cents }));
        }
        let sum = |name: &'static str, current: i32, delta: i32| {
            current.checked_add(delta).ok_or_else(|| {
                invalid(ReferenceError::RelativeIntervalOutOfRange {
                    name,
                    value: i64::from(current) + i64::from(delta),
                })
            })
        };
        let n_per = sum("n_per", self.displacement.n_per, delta.n_per)?;
        let n_gen = sum("n_gen", self.displacement.n_gen, delta.n_gen)?;
        let cents = f64::from(n_per) * period_cents + f64::from(n_gen) * generator_cents;
        let frequency = melo_defaults::CONCERT_PITCH_A4_HZ * 2.0_f64.powf((self.initial.cents_from_a4() + cents) / 1200.0);
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err(invalid(ReferenceError::RelativeFrequencyNoFrequency { frequency_hz: frequency }));
        }
        self.displacement = LatticeDeltaV1 { n_per, n_gen };
        self.cents = cents;
        Ok(())
    }
}

/// Exact nonnegative score time, normalized without floating point.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
// Reading one from JSON checks only its shape; `CheckAfterReading` checks
// its values and normalizes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreTime {
    numerator: i64,
    denominator: u64,
}

impl CheckAfterReading for ScoreTime {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Self::new(self.numerator, self.denominator).map_err(|error| refused_at(path, error))
    }
}

impl ScoreTime {
    /// Normalize a position inside an exact interval, postponing floating-point
    /// conversion until after subtraction so large absolute times do not cancel.
    pub fn fraction_between(self, start: Self, end: Self) -> Result<f64, MeloStaffError> {
        if end <= start || self < start || self > end {
            return Err(invalid(ReferenceError::ScoreTimeOutsideCurve { at: self, start, end }));
        }
        let elapsed = i128::from(self.numerator) * i128::from(start.denominator)
            - i128::from(start.numerator) * i128::from(self.denominator);
        let duration = i128::from(end.numerator) * i128::from(start.denominator)
            - i128::from(start.numerator) * i128::from(end.denominator);
        Ok(elapsed as f64 / duration as f64 * end.denominator as f64 / self.denominator as f64)
    }
    /// Add exact score durations without passing through a floating clock.
    pub fn checked_add(self, other: Self) -> Result<Self, MeloStaffError> {
        let (mut a, mut b) = (self.denominator, other.denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let left = u128::from(self.numerator as u64) * u128::from(other.denominator / a);
        let right = u128::from(other.numerator as u64) * u128::from(self.denominator / a);
        let numerator = left
            .checked_add(right)
            .ok_or(invalid(ReferenceError::ScoreTimeOverflow))?;
        let denominator = u128::from(self.denominator / a) * u128::from(other.denominator);
        let (mut gcd, mut rem) = (numerator, denominator);
        while rem != 0 {
            (gcd, rem) = (rem, gcd % rem);
        }
        Self::new(
            i64::try_from(numerator / gcd).map_err(|_| invalid(ReferenceError::ScoreTimeOverflow))?,
            u64::try_from(denominator / gcd).map_err(|_| invalid(ReferenceError::ScoreTimeOverflow))?,
        )
    }

    pub fn new(numerator: i64, denominator: u64) -> Result<Self, MeloStaffError> {
        if numerator < 0 || denominator == 0 {
            return Err(invalid(ReferenceError::ScoreTimeInvalid { numerator, denominator }));
        }
        let (mut a, mut b) = (numerator as u64, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ok(Self {
            numerator: (numerator as u64 / a) as i64,
            denominator: denominator / a,
        })
    }
}

impl Ord for ScoreTime {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (i128::from(self.numerator) * i128::from(other.denominator))
            .cmp(&(i128::from(other.numerator) * i128::from(self.denominator)))
    }
}

impl PartialOrd for ScoreTime {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ReferenceTimelineVersion {
    #[serde(rename = "melostaff-reference-v1")]
    V1,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelativeKeyEvent {
    at: ScoreTime,
    interval: LatticeDeltaV1,
}

impl CheckAfterReading for RelativeKeyEvent {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Ok(Self { at: self.at.check_after_reading(&path_field(path, "at"))?, interval: self.interval })
    }
}

/// The sole stored reference authority: one initial spelling plus relative events.
// Reading one from JSON checks only its shape; `CheckAfterReading` checks
// its values.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceTimeline {
    schema: ReferenceTimelineVersion,
    initial: SpelledPitch,
    events: Vec<RelativeKeyEvent>,
}

impl CheckAfterReading for ReferenceTimeline {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        let timeline = Self {
            schema: self.schema,
            initial: self.initial.check_after_reading(&path_field(path, "initial"))?,
            events: self.events.check_after_reading(&path_field(path, "events"))?,
        };
        timeline
            .check_events()
            .map_err(|(index, error)| refused_at(&format!("{}[{index}]", path_field(path, "events")), error))?;
        Ok(timeline)
    }
}

/// Tuning supplied by the owning musical timeline, never copied into a key event.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TuningAt {
    pub at: ScoreTime,
    pub generator_cents: f64,
    pub period_cents: f64,
    /// The Tone Diamond point in effect from `at` on; absent when none is
    /// stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone_diamond: Option<crate::ToneDiamondPointV1>,
}

impl CheckAfterReading for TuningAt {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Ok(Self { at: self.at.check_after_reading(&path_field(path, "at"))?, ..self })
    }
}

impl ReferenceTimeline {
    pub fn initial(&self) -> SpelledPitch {
        self.initial
    }

    pub fn events(&self) -> &[RelativeKeyEvent] {
        &self.events
    }

    pub fn new(initial: SpelledPitch) -> Self {
        Self {
            schema: ReferenceTimelineVersion::V1,
            initial,
            events: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), MeloStaffError> {
        self.initial.validate()?;
        self.check_events().map_err(|(_index, error)| error)
    }

    /// The key changes' order and intervals; a refusal names the event's index.
    fn check_events(&self) -> Result<(), (usize, MeloStaffError)> {
        let mut previous = ScoreTime { numerator: 0, denominator: 1 };
        for (index, event) in self.events.iter().enumerate() {
            if event.at <= previous {
                return Err((index, invalid(ReferenceError::KeyChangesNotIncreasing { at: event.at })));
            }
            if event.interval.n_per == 0 && event.interval.n_gen == 0 {
                return Err((index, invalid(ReferenceError::KeyChangeZero { at: event.at })));
            }
            previous = event.at;
        }
        Ok(())
    }

    pub fn set_change(
        &mut self,
        at: ScoreTime,
        interval: LatticeDeltaV1,
    ) -> Result<bool, MeloStaffError> {
        if at.numerator == 0 {
            return Err(invalid(ReferenceError::KeyChangeAtStart));
        }
        if interval.n_per == 0 && interval.n_gen == 0 {
            return Ok(self.remove_change(at));
        }
        match self.events.binary_search_by_key(&at, |event| event.at) {
            Ok(index) => {
                if self.events[index].interval == interval {
                    return Ok(false);
                }
                self.events[index].interval = interval;
            }
            Err(index) => self.events.insert(index, RelativeKeyEvent { at, interval }),
        }
        Ok(true)
    }

    pub fn remove_change(&mut self, at: ScoreTime) -> bool {
        if let Ok(index) = self.events.binary_search_by_key(&at, |event| event.at) {
            self.events.remove(index);
            true
        } else {
            false
        }
    }

    pub fn resolve(
        &self,
        at: ScoreTime,
        initial_generator: f64,
        initial_period: f64,
        tunings: &[TuningAt],
    ) -> Result<ReferenceProjection, MeloStaffError> {
        self.validate()?;
        let valid_tuning = |generator: f64, period: f64| {
            generator.is_finite() && period.is_finite() && period > 0.0
        };
        if !valid_tuning(initial_generator, initial_period) {
            return Err(invalid(ReferenceError::InitialTuningInvalid {
                generator_cents: initial_generator,
                period_cents: initial_period,
            }));
        }
        let mut previous = ScoreTime::new(0, 1)?;
        for tuning in tunings {
            if tuning.at <= previous {
                return Err(invalid(ReferenceError::TuningChangesNotIncreasing { at: tuning.at }));
            }
            if !valid_tuning(tuning.generator_cents, tuning.period_cents) {
                return Err(invalid(ReferenceError::TuningChangeInvalid {
                    at: tuning.at,
                    generator_cents: tuning.generator_cents,
                    period_cents: tuning.period_cents,
                }));
            }
            previous = tuning.at;
        }
        let mut projection = ReferenceProjection::new(self.initial);
        let (generator, period) = tunings.iter().rev().find(|tuning| tuning.at <= at)
            .map(|tuning| (tuning.generator_cents, tuning.period_cents))
            .unwrap_or((initial_generator, initial_period));
        for event in self.events.iter().take_while(|event| event.at <= at) {
            projection.advance(event.interval, generator, period)?;
        }
        Ok(projection)
    }
}

impl RelativeKeyEvent {
    pub fn at(&self) -> ScoreTime {
        self.at
    }
    pub fn interval(&self) -> LatticeDeltaV1 {
        self.interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_interval_expressions_preserve_unrestricted_vectors() {
        for (text, expected) in [
            (
                "M6",
                LatticeDeltaV1 {
                    n_per: -1,
                    n_gen: 3,
                },
            ),
            (
                "-M6",
                LatticeDeltaV1 {
                    n_per: 1,
                    n_gen: -3,
                },
            ),
            ("P8 + M6", LatticeDeltaV1 { n_per: 0, n_gen: 3 }),
            (
                "7*M5 - 4*P8",
                LatticeDeltaV1 {
                    n_per: -4,
                    n_gen: 7,
                },
            ),
            (
                "5*M5 - 3*P8",
                LatticeDeltaV1 {
                    n_per: -3,
                    n_gen: 5,
                },
            ),
            (
                "100*M5 - 57*P8",
                LatticeDeltaV1 {
                    n_per: -57,
                    n_gen: 100,
                },
            ),
        ] {
            assert_eq!(parse_relative_interval(text).unwrap(), expected);
            assert_eq!(
                parse_relative_interval(&relative_interval_text(expected)).unwrap(),
                expected
            );
        }
        for text in [
            "64",
            "D4",
            "M6 +",
            "P8  M6",
            "2.5*M5",
            "2147483648*P8",
            "P8 + pitch:C4",
        ] {
            assert!(parse_relative_interval(text).is_err(), "{text}");
        }
    }

    #[test]
    fn canonical_timeline_has_one_spelled_anchor_and_only_relative_events() {
        let mut timeline = ReferenceTimeline::new(SpelledPitch::parse("D4").unwrap());
        let time = ScoreTime::new(7, 8).unwrap();
        let delta = crate::LatticeDeltaV1 {
            n_per: -1,
            n_gen: 3,
        };
        timeline.set_change(time, delta).unwrap();
        let original_events = serde_json::to_value(&timeline).unwrap()["events"].clone();
        timeline.initial = SpelledPitch::parse("D♭4").unwrap();
        timeline.initial = SpelledPitch::parse("C♯4").unwrap();
        let json = serde_json::to_value(&timeline).unwrap();
        assert_eq!(json["events"], original_events);
        assert_eq!(json["initial"]["step"], "C");
        assert_eq!(
            json["events"][0]["interval"],
            serde_json::json!({"nPer": -1, "nGen": 3})
        );
        for forbidden in ["key_number", "hertz", "reference", "cents"] {
            assert!(!serde_json::to_string(&timeline)
                .unwrap()
                .contains(&format!("\"{forbidden}\":")));
        }
        assert!(timeline.remove_change(time));
        assert!(!timeline.remove_change(time));
        assert!(timeline.events.is_empty());
    }

    #[test]
    fn exact_times_and_relative_displacements_use_current_tuning() {
        let mut timeline = ReferenceTimeline::new(SpelledPitch::parse("D4").unwrap());
        let at = ScoreTime::new(7, 8).unwrap();
        let after = ScoreTime::new(15, 16).unwrap();
        timeline
            .set_change(
                at,
                crate::LatticeDeltaV1 {
                    n_per: -1,
                    n_gen: 3,
                },
            )
            .unwrap();
        timeline
            .set_change(after, crate::LatticeDeltaV1 { n_per: 0, n_gen: 1 })
            .unwrap();
        let tuning = vec![TuningAt {
            at,
            generator_cents: 720.0,
            period_cents: 1200.0,
            tone_diamond: None,
        }];
        let first = timeline.resolve(at, 700.0, 1200.0, &tuning).unwrap();
        assert!(
            (first.frequency_hz() / timeline.initial.frequency_hz() - 2.0_f64.powf(960.0 / 1200.0))
                .abs()
                < 1e-12
        );
        let last = timeline.resolve(after, 700.0, 1200.0, &tuning).unwrap();
        assert!(
            (last.frequency_hz() / timeline.initial.frequency_hz() - 2.0_f64.powf(1680.0 / 1200.0))
                .abs()
                < 1e-12
        );
        assert_eq!(ScoreTime::new(14, 16).unwrap(), at);
        assert!(ScoreTime::new(-1, 1).is_err());
        assert!(ScoreTime::new(1, 0).is_err());
        assert!(
            ScoreTime::new(i64::MAX - 1, u64::MAX).unwrap()
                < ScoreTime::new(i64::MAX, u64::MAX).unwrap()
        );
        let before = serde_json::to_value(&timeline).unwrap();
        assert!(timeline
            .set_change(
                ScoreTime::new(0, 1).unwrap(),
                crate::LatticeDeltaV1 { n_per: 0, n_gen: 1 }
            )
            .is_err());
        assert_eq!(serde_json::to_value(&timeline).unwrap(), before);
    }

    #[test]
    fn spelling_survives_even_when_sound_coincides() {
        let sharp = SpelledPitch::parse("C♯4").unwrap();
        let flat = SpelledPitch::parse("Db4").unwrap();
        assert_ne!(sharp, flat);
        assert_ne!(sharp.lattice_from_a4(), flat.lattice_from_a4());
        assert_eq!(sharp.frequency_hz(), flat.frequency_hz());
        assert_eq!(sharp.to_string(), "C♯4");
        assert_eq!(flat.to_string(), "D♭4");
        let json = serde_json::to_string(&sharp).unwrap();
        assert_eq!(json, r#"{"step":"C","alter":1,"octave":4}"#);
        assert_eq!(serde_json::from_str::<SpelledPitch>(&json).unwrap(), sharp);
        assert!(serde_json::from_str::<SpelledPitch>(r#"{"key_number":61}"#).is_err());
    }

    #[test]
    fn the_displacement_between_two_pitch_names_is_their_lattice_difference() {
        let c4 = SpelledPitch::new('C', 0, 4).unwrap();
        let delta = |to: SpelledPitch| c4.displacement_to(to).unwrap();
        assert_eq!(delta(SpelledPitch::new('G', 0, 4).unwrap()), LatticeDeltaV1 { n_per: 0, n_gen: 1 });
        assert_eq!(delta(SpelledPitch::new('D', 0, 4).unwrap()), LatticeDeltaV1 { n_per: -1, n_gen: 2 });
        assert_eq!(delta(SpelledPitch::new('C', 0, 10).unwrap()), LatticeDeltaV1 { n_per: 6, n_gen: 0 });
        assert_eq!(delta(c4), LatticeDeltaV1 { n_per: 0, n_gen: 0 });
    }

    #[test]
    fn conventional_octaves_and_double_accidentals_are_exact() {
        // Which texts name these pitches is a reader's rule, not this
        // crate's.
        for ((step, alter, octave), normalized, frequency) in [
            (('A', 0, 4), "A4", 440.0),
            (('C', 0, 4), "C4", 261.6255653005986),
            (('B', 1, 3), "B♯3", 261.6255653005986),
            (('C', -1, 4), "C♭4", 246.94165062806206),
            (('C', 2, 4), "C𝄪4", 293.6647679174076),
            (('D', -2, 4), "D𝄫4", 261.6255653005986),
            (('C', 0, -2), "C-2", 4.0878994578218535),
            (('C', 0, 10), "C10", 16744.036179238312),
        ] {
            let pitch = SpelledPitch::new(step, alter, octave).unwrap();
            assert_eq!(pitch.to_string(), normalized);
            assert!((pitch.frequency_hz() - frequency).abs() < 1e-9);
            assert_eq!(
                SpelledPitch::from_lattice_from_a4(pitch.lattice_from_a4()).unwrap(),
                pitch
            );
        }
        for (step, alter, octave) in [('H', 0, 4), ('C', 3, 4), ('C', 0, 9999)] {
            assert!(SpelledPitch::new(step, alter, octave).is_err(), "{step} {alter} {octave}");
        }
    }

    #[test]
    fn relative_identity_survives_revisions_and_uses_current_tuning() {
        for generator in [700.0, 4800.0 / 7.0, 720.0] {
            let initial = SpelledPitch::parse("D4").unwrap();
            let mut projection = ReferenceProjection::new(initial);
            // New Do takes preceding La: +M6 = (-1, 3), not its inverse.
            projection
                .advance(
                    crate::LatticeDeltaV1 {
                        n_per: -1,
                        n_gen: 3,
                    },
                    generator,
                    1200.0,
                )
                .unwrap();
            let ratio = 2.0_f64.powf((-1200.0 + 3.0 * generator) / 1200.0);
            assert!((projection.frequency_hz() / initial.frequency_hz() - ratio).abs() < 1e-12);
            let old_delta = projection.displacement();
            projection.set_initial(SpelledPitch::parse("C♯4").unwrap());
            assert_eq!(projection.displacement(), old_delta);
            assert!(
                (projection.frequency_hz() / SpelledPitch::parse("C♯4").unwrap().frequency_hz()
                    - ratio)
                    .abs()
                    < 1e-12
            );
            // Current tuning applies to the entire accumulated lattice displacement.
            projection
                .advance(
                    crate::LatticeDeltaV1 {
                        n_per: 1,
                        n_gen: -1,
                    },
                    700.0,
                    1200.0,
                )
                .unwrap();
            assert!(
                (projection.frequency_hz() / SpelledPitch::parse("C♯4").unwrap().frequency_hz()
                    - 2.0_f64.powf(1400.0 / 1200.0))
                .abs()
                    < 1e-12
            );
        }
        for (generator, coincident) in [
            (
                4800.0 / 7.0,
                crate::LatticeDeltaV1 {
                    n_per: -4,
                    n_gen: 7,
                },
            ),
            (
                720.0,
                crate::LatticeDeltaV1 {
                    n_per: -3,
                    n_gen: 5,
                },
            ),
        ] {
            let initial = SpelledPitch::parse("D4").unwrap();
            let mut projection = ReferenceProjection::new(initial);
            projection.advance(coincident, generator, 1200.0).unwrap();
            assert_eq!(projection.displacement(), coincident);
            assert!((projection.frequency_hz() - initial.frequency_hz()).abs() < 1e-9);
        }
    }
}
