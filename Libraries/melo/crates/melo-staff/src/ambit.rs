// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use super::{TonicAmbitV1, CENTS_TOLERANCE_V1};

/// Musical centering is qualitative. For automatic authoring, compare the
/// root-mean-square reach below and above each possible tonic. Count each
/// supplied note once, with zero reach on the opposite side. This accounts
/// for both distance and recurrence. The common denominator cancels.
/// The threefold allowance is an estimation choice, not a musical boundary.
pub(super) fn estimate_balance(pitches: &[f64], phase: f64, period_cents: f64) -> TonicAmbitV1 {
    const REACH_RATIO: f64 = 3.0;
    debug_assert!(!pitches.is_empty());
    let low = pitches.iter().copied().fold(f64::INFINITY, f64::min);
    let high = pitches.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut first = ((low - phase) / period_cents).floor() as i64;
    let mut last = ((high - phase) / period_cents).ceil() as i64;
    // Moving the tonic up only increases downward reach and decreases
    // upward reach. Search even very broad ranges without enumerating them.
    while first <= last {
        let period = first.midpoint(last);
        let tonic = phase + period as f64 * period_cents;
        let (mut below, mut above) = (0.0_f64, 0.0_f64);
        for &pitch in pitches {
            let distance = pitch - tonic;
            if distance < -CENTS_TOLERANCE_V1 {
                below += distance * distance;
            } else if distance > CENTS_TOLERANCE_V1 {
                above += distance * distance;
            }
        }
        if below > 0.0
            && above > 0.0
            && below.max(above) <= REACH_RATIO * REACH_RATIO * below.min(above)
        {
            return TonicAmbitV1::TonicCentered;
        }
        if below < above {
            let Some(next) = period.checked_add(1) else {
                break;
            };
            first = next;
        } else {
            let Some(previous) = period.checked_sub(1) else {
                break;
            };
            last = previous;
        }
    }
    TonicAmbitV1::TonicBounded
}

#[cfg(test)]
mod tests {
    use super::*;
    use TonicAmbitV1::{TonicBounded, TonicCentered};

    #[test]
    fn reach_is_relative_and_the_tonic_need_not_sound() {
        for period in [700.0, 1200.0, 1901.955] {
            for scale in [0.01, 0.1, 0.3] {
                let unit = period * scale;
                let pitches = [-2.5 * unit, unit];
                assert_eq!(estimate_balance(&pitches, period, period), TonicCentered);
            }
        }
    }

    #[test]
    fn recurrence_distinguishes_a_brief_excursion_from_sustained_use_of_both_sides() {
        let mut pitches = vec![-400.0, 400.0];
        assert_eq!(estimate_balance(&pitches, 0.0, 1200.0), TonicCentered);
        pitches.extend([400.0; 12]);
        assert_eq!(estimate_balance(&pitches, 0.0, 1200.0), TonicBounded);
        pitches.reverse();
        assert_eq!(estimate_balance(&pitches, 0.0, 1200.0), TonicBounded);
    }

    #[test]
    fn register_search_agrees_with_examining_each_tonic() {
        for a in -13..=13 {
            for b in -13..=13 {
                let pitches = [100.0 * a as f64, 100.0 * b as f64, 200.0];
                let centered = (-2..=2).any(|n| {
                    let distance = pitches.map(|p| p - 1200.0 * n as f64);
                    let down: f64 = distance.iter().map(|d| d.min(0.0).powi(2)).sum();
                    let up: f64 = distance.iter().map(|d| d.max(0.0).powi(2)).sum();
                    down > 0.0 && up > 0.0 && down.max(up) <= 9.0 * down.min(up)
                });
                assert_eq!(
                    estimate_balance(&pitches, 0.0, 1200.0) == TonicCentered,
                    centered
                );
            }
        }
    }
}
