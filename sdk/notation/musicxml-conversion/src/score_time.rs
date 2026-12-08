// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Exact positions in a score, as reduced fractions of a whole note.
//!
//! The conversion workflows add MusicXML durations and compare positions.
//! That is ordinary fraction arithmetic, not a fact of the MeloPresto Music
//! System (`KERN-001`), so it lives here. A position travels to `melo-api` in
//! the `{"numerator":…,"denominator":…}` shape every staff function reads.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A nonnegative fraction kept in lowest terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Fields")]
pub struct ScoreTime {
    numerator: i64,
    denominator: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    numerator: i64,
    denominator: u64,
}

impl TryFrom<Fields> for ScoreTime {
    type Error = String;
    fn try_from(value: Fields) -> Result<Self, Self::Error> {
        Self::new(value.numerator, value.denominator)
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl ScoreTime {
    pub const ZERO: Self = Self { numerator: 0, denominator: 1 };

    pub fn new(numerator: i64, denominator: u64) -> Result<Self, String> {
        if numerator < 0 || denominator == 0 {
            return Err("A score position needs a nonnegative numerator and a positive denominator.".into());
        }
        let divisor = gcd(numerator as u128, u128::from(denominator)) as u64;
        Ok(Self {
            numerator: (numerator as u64 / divisor) as i64,
            denominator: denominator / divisor,
        })
    }

    /// The exact sum, refused when it leaves the stored integer range.
    pub fn checked_add(self, other: Self) -> Result<Self, String> {
        let numerator = (self.numerator as u128) * u128::from(other.denominator)
            + (other.numerator as u128) * u128::from(self.denominator);
        let denominator = u128::from(self.denominator) * u128::from(other.denominator);
        let divisor = gcd(numerator, denominator);
        let overflow = || "A score position exceeds the exact range.".to_string();
        Self::new(
            i64::try_from(numerator / divisor).map_err(|_| overflow())?,
            u64::try_from(denominator / divisor).map_err(|_| overflow())?,
        )
    }

    /// The `{"numerator":…,"denominator":…}` text `melo-api` reads.
    pub fn to_json(self) -> String {
        serde_json::json!({"numerator": self.numerator, "denominator": self.denominator}).to_string()
    }
}

impl Ord for ScoreTime {
    fn cmp(&self, other: &Self) -> Ordering {
        (i128::from(self.numerator) * i128::from(other.denominator))
            .cmp(&(i128::from(other.numerator) * i128::from(self.denominator)))
    }
}

impl PartialOrd for ScoreTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_reduced_compared_and_added_exactly() {
        assert_eq!(ScoreTime::new(2, 8).unwrap(), ScoreTime::new(1, 4).unwrap());
        assert_eq!(ScoreTime::new(0, 7).unwrap(), ScoreTime::ZERO);
        assert!(ScoreTime::new(1, 3).unwrap() < ScoreTime::new(1, 2).unwrap());
        let sum = ScoreTime::new(1, 4).unwrap().checked_add(ScoreTime::new(1, 6).unwrap()).unwrap();
        assert_eq!(sum, ScoreTime::new(5, 12).unwrap());
        assert!(ScoreTime::new(-1, 4).is_err());
        assert!(ScoreTime::new(1, 0).is_err());
        assert!(ScoreTime::new(i64::MAX, 1).unwrap().checked_add(ScoreTime::new(1, 1).unwrap()).is_err());
        assert_eq!(serde_json::to_string(&ScoreTime::new(6, 8).unwrap()).unwrap(), r#"{"numerator":3,"denominator":4}"#);
    }
}
