//! Blue Axis evaluator — generic per-note-class bend functions on one shared axis.
//!
//! The axis position `t` is a dimensionless scalar clamped to `[-1.0, +1.0]`
//! (axis-units, NOT cents). It is the single common input to independent
//! per-note-class tuning functions: each mapped generator class converts the
//! shared axis position into its own tuning deviation, in cents, from that
//! class's tempered center. All pitch meaning lives inside the per-class
//! functions; the axis itself is only the shared gesture coordinate.
//!
//! Trajectory law: piecewise-linear in cents between adjacent alignment
//! points; positions beyond the outermost points clamp to the end values.
//! At an alignment point whose target is a whole-number ratio, the function
//! returns exactly `1200·log2(ratio) - center` (full-precision ratio cents,
//! never display rounding); at a `TemperedCenter` target it returns exactly
//! `0.0`, so a centered axis is a bit-exact no-op. Classes without a map
//! entry always return exactly `0.0` at every `t`.
//!
//! This module is generic rank-2 machinery: it speaks generator integers
//! (`n_gen`, the note class's generator count) and cents only. The MeloPresto blues
//! dataset that feeds it — and its pedagogy naming — lives in the MeloPresto layer
//! (`melo-sound`), per the dt-*/melo-* vocabulary split.
//!
//! Real-time shape: `BlueAxisEvaluator` reads its dataset where it stands, and
//! each alignment states its deviation as a constant; each `delta_cents` call
//! is a class lookup, a clamp, a segment lookup and one linear interpolation,
//! with no logarithm and no allocation.

/// Lowest valid axis position (inputs below clamp here).
pub const BLUE_AXIS_MIN: f64 = -1.0;
/// Highest valid axis position (inputs above clamp here).
pub const BLUE_AXIS_MAX: f64 = 1.0;

/// Exact cents of a whole-number frequency ratio: `1200·log2(num/den)`.
pub fn ratio_cents(num: u32, den: u32) -> f64 {
    1200.0 * (num as f64 / den as f64).log2()
}

/// Target tuning at one alignment position.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum BlueAxisTarget {
    /// Exactly the class's tempered center at this position (deviation `0.0`).
    TemperedCenter,
    /// An exact whole-number ratio; the deviation is
    /// `1200·log2(num/den) - center_cents` for the owning class.
    Ratio { num: u32, den: u32 },
}

/// One alignment point: an axis position and the tuning target reached there.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BlueAxisAlignment {
    /// Axis position in `[-1.0, +1.0]`, binding as authored.
    pub position: f64,
    /// Tuning target at this position.
    pub target: BlueAxisTarget,
    /// The deviation the target gives, in cents: `0.0` for the tempered
    /// center, `1200·log2(num/den) - center_cents` for a ratio. It is stated
    /// as a constant so that evaluation computes no logarithm; a dataset's
    /// tests hold each one to the computed value bit for bit.
    pub delta_cents: f64,
}

/// The bend map for one note class: ordered alignment points plus the
/// tempered-center anchor (in cents) that ratio targets were authored against.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BlueAxisClassMap {
    /// The note class's generator count (its rank-2 lattice identity).
    pub n_gen: i8,
    /// The class's anchor tempered center in cents (deviations are relative
    /// to the class's current tempered pitch; ratio targets are exact against
    /// this authored anchor by construction).
    pub center_cents: f64,
    /// Alignment points in strictly ascending `position` order.
    pub alignments: &'static [BlueAxisAlignment],
}

/// Evaluates the per-class Blue Axis functions of one dataset; evaluate per
/// voice with [`Self::delta_cents`]. It reads the dataset where it stands, so
/// neither constructing it nor evaluating it asks for memory.
#[derive(Debug, Clone, Copy)]
pub struct BlueAxisEvaluator<'a> {
    maps: &'a [BlueAxisClassMap],
}

/// Why a Blue Axis dataset was refused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlueAxisMapError {
    /// Two class maps name the same generator class.
    DuplicateClass { n_gen: i8 },
    /// A class's tempered center is not finite.
    CenterNotFinite { n_gen: i8 },
    /// A class has fewer than two alignment points.
    TooFewAlignments { n_gen: i8 },
    /// An alignment position is not finite or is outside `min..=max`.
    PositionOutOfRange { n_gen: i8, value: f64, min: f64, max: f64 },
    /// A class's alignment positions do not strictly ascend.
    PositionsNotAscending { n_gen: i8 },
    /// A ratio target has a zero numerator or denominator.
    RatioInvalid { n_gen: i8, num: u32, den: u32 },
}

impl std::fmt::Display for BlueAxisMapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::DuplicateClass { n_gen } => write!(f, "duplicate Blue Axis class n_gen {n_gen}"),
            Self::CenterNotFinite { n_gen } => {
                write!(f, "non-finite Blue Axis center for n_gen {n_gen}")
            }
            Self::TooFewAlignments { n_gen } => write!(
                f,
                "Blue Axis class n_gen {n_gen} needs at least two alignment points"
            ),
            Self::PositionOutOfRange { n_gen, value, .. } => {
                write!(f, "Blue Axis position {value} out of range for n_gen {n_gen}")
            }
            Self::PositionsNotAscending { n_gen } => write!(
                f,
                "Blue Axis positions must be strictly ascending for n_gen {n_gen}"
            ),
            Self::RatioInvalid { n_gen, num, den } => {
                write!(f, "Blue Axis ratio {num}/{den} invalid for n_gen {n_gen}")
            }
        }
    }
}

impl std::error::Error for BlueAxisMapError {}

impl<'a> BlueAxisEvaluator<'a> {
    /// An evaluator of a dataset that [`Self::from_maps`] accepts and whose
    /// stated deviations equal the computed ones; a test of the dataset
    /// checks both, so nothing is checked here and the evaluator can be a
    /// constant.
    pub const fn from_checked_maps(maps: &'a [BlueAxisClassMap]) -> Self {
        Self { maps }
    }

    /// Build an evaluator from per-class maps, validating dataset shape:
    /// at least two alignment points per class, strictly ascending positions
    /// within `[-1.0, +1.0]`, positive finite ratios, finite centers, and no
    /// duplicate class keys.
    pub fn from_maps(maps: &'a [BlueAxisClassMap]) -> Result<Self, BlueAxisMapError> {
        for (index, map) in maps.iter().enumerate() {
            if maps[..index].iter().any(|earlier| earlier.n_gen == map.n_gen) {
                return Err(BlueAxisMapError::DuplicateClass { n_gen: map.n_gen });
            }
            if !map.center_cents.is_finite() {
                return Err(BlueAxisMapError::CenterNotFinite { n_gen: map.n_gen });
            }
            if map.alignments.len() < 2 {
                return Err(BlueAxisMapError::TooFewAlignments { n_gen: map.n_gen });
            }
            let mut prev = f64::NEG_INFINITY;
            for a in map.alignments {
                if !a.position.is_finite()
                    || a.position < BLUE_AXIS_MIN
                    || a.position > BLUE_AXIS_MAX
                {
                    return Err(BlueAxisMapError::PositionOutOfRange {
                        n_gen: map.n_gen,
                        value: a.position,
                        min: BLUE_AXIS_MIN,
                        max: BLUE_AXIS_MAX,
                    });
                }
                if a.position <= prev {
                    return Err(BlueAxisMapError::PositionsNotAscending { n_gen: map.n_gen });
                }
                prev = a.position;
                if let BlueAxisTarget::Ratio { num, den } = a.target {
                    if num == 0 || den == 0 {
                        return Err(BlueAxisMapError::RatioInvalid {
                            n_gen: map.n_gen,
                            num,
                            den,
                        });
                    }
                }
            }
        }
        Ok(Self { maps })
    }

    /// The tuning deviation, in cents from the class's current tempered pitch,
    /// for generator class `n_gen` at axis position `t`.
    ///
    /// `t` clamps to `[-1.0, +1.0]`; classes without a map entry return
    /// exactly `0.0` at every `t`; non-finite `t` (unreachable through the
    /// engine's validated setters) returns `0.0`.
    pub fn delta_cents(&self, n_gen: i8, t: f64) -> f64 {
        let Some(map) = self.maps.iter().find(|map| map.n_gen == n_gen) else {
            return 0.0;
        };
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(BLUE_AXIS_MIN, BLUE_AXIS_MAX);
        let points = map.alignments;
        // Clamp beyond the authored ends.
        let (first, last) = (&points[0], &points[points.len() - 1]);
        if t <= first.position {
            return first.delta_cents;
        }
        if t >= last.position {
            return last.delta_cents;
        }
        // Segment lookup; exact node hits return the node's deviation
        // bit-exactly (the alignment constraint), interior positions
        // interpolate linearly in cents (the trajectory law).
        match points.binary_search_by(|a| a.position.partial_cmp(&t).expect("finite positions")) {
            Ok(i) => points[i].delta_cents,
            Err(i) => {
                let (p0, d0) = (points[i - 1].position, points[i - 1].delta_cents);
                let (p1, d1) = (points[i].position, points[i].delta_cents);
                d0 + (t - p0) * (d1 - d0) / (p1 - p0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> BlueAxisEvaluator<'static> {
        // A generic two-class synthetic map (not the MeloPresto blues dataset):
        // class +2 bends between two ratio targets around a 400.0 center;
        // class -1 has a flat-then-moving shape.
        static A: [BlueAxisAlignment; 3] = [
            BlueAxisAlignment {
                position: -1.0,
                target: BlueAxisTarget::Ratio { num: 5, den: 4 },
                delta_cents: -13.686286135165176,
            },
            BlueAxisAlignment {
                position: 0.0,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: 1.0,
                target: BlueAxisTarget::Ratio { num: 9, den: 7 },
                delta_cents: 35.08409526165002,
            },
        ];
        static B: [BlueAxisAlignment; 2] = [
            BlueAxisAlignment {
                position: -0.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: 0.5,
                target: BlueAxisTarget::Ratio { num: 3, den: 2 },
                delta_cents: 1.955000865387433,
            },
        ];
        static MAPS: [BlueAxisClassMap; 2] = [
            BlueAxisClassMap {
                n_gen: 2,
                center_cents: 400.0,
                alignments: &A,
            },
            BlueAxisClassMap {
                n_gen: -1,
                center_cents: 700.0,
                alignments: &B,
            },
        ];
        BlueAxisEvaluator::from_maps(&MAPS).expect("synthetic map is valid")
    }

    #[test]
    fn the_synthetic_deviations_are_the_computed_ones() {
        for map in synthetic().maps {
            for alignment in map.alignments {
                let computed = match alignment.target {
                    BlueAxisTarget::TemperedCenter => 0.0,
                    BlueAxisTarget::Ratio { num, den } => ratio_cents(num, den) - map.center_cents,
                };
                assert_eq!(alignment.delta_cents.to_bits(), computed.to_bits());
            }
        }
    }

    #[test]
    fn ratio_cents_matches_known_identities() {
        assert!((ratio_cents(3, 2) - 701.9550008653874).abs() < 1e-9);
        assert!((ratio_cents(2, 1) - 1200.0).abs() < 1e-12);
        assert_eq!(ratio_cents(1, 1), 0.0);
    }

    #[test]
    fn node_hits_are_exact_and_center_is_exact_zero() {
        let e = synthetic();
        assert_eq!(e.delta_cents(2, 0.0), 0.0);
        assert_eq!(e.delta_cents(2, -1.0), ratio_cents(5, 4) - 400.0);
        assert_eq!(e.delta_cents(2, 1.0), ratio_cents(9, 7) - 400.0);
        assert_eq!(e.delta_cents(-1, -0.5), 0.0);
        assert_eq!(e.delta_cents(-1, 0.5), ratio_cents(3, 2) - 700.0);
    }

    #[test]
    fn interior_positions_interpolate_linearly_in_cents() {
        let e = synthetic();
        let end = ratio_cents(9, 7) - 400.0;
        let mid = e.delta_cents(2, 0.5);
        assert!((mid - end * 0.5).abs() < 1e-9, "mid was {mid}");
        let quarter = e.delta_cents(2, 0.25);
        assert!((quarter - end * 0.25).abs() < 1e-9, "quarter was {quarter}");
    }

    #[test]
    fn positions_beyond_ends_clamp_to_end_values() {
        let e = synthetic();
        assert_eq!(e.delta_cents(2, -2.0), e.delta_cents(2, -1.0));
        assert_eq!(e.delta_cents(2, 7.5), e.delta_cents(2, 1.0));
        // Class -1's authored ends sit inside [-1, 1]; outside them it holds.
        assert_eq!(e.delta_cents(-1, -1.0), 0.0);
        assert_eq!(e.delta_cents(-1, 0.75), e.delta_cents(-1, 0.5));
    }

    #[test]
    fn unmapped_classes_and_non_finite_input_return_exact_zero() {
        let e = synthetic();
        for n_gen in [-10i8, -5, -4, 0, 1, 4, 10] {
            for t in [-1.0, -0.474, 0.0, 0.153, 1.0] {
                assert_eq!(e.delta_cents(n_gen, t), 0.0);
            }
        }
        // Non-finite t is unreachable through the engine's validated setters
        // (live-parameter validation rejects it); the evaluator's defensive
        // contract is a neutral 0.0, never a bend.
        assert_eq!(e.delta_cents(2, f64::NAN), 0.0);
        assert_eq!(e.delta_cents(2, f64::INFINITY), 0.0);
        assert_eq!(e.delta_cents(2, f64::NEG_INFINITY), 0.0);
    }

    #[test]
    fn from_maps_rejects_malformed_datasets() {
        static ONE: [BlueAxisAlignment; 1] = [BlueAxisAlignment {
            position: 0.0,
            target: BlueAxisTarget::TemperedCenter,
            delta_cents: 0.0,
        }];
        assert_eq!(BlueAxisEvaluator::from_maps(&[BlueAxisClassMap {
            n_gen: 0,
            center_cents: 0.0,
            alignments: &ONE,
        }])
        .unwrap_err(), BlueAxisMapError::TooFewAlignments { n_gen: 0 });

        static UNSORTED: [BlueAxisAlignment; 2] = [
            BlueAxisAlignment {
                position: 0.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: -0.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
        ];
        assert_eq!(BlueAxisEvaluator::from_maps(&[BlueAxisClassMap {
            n_gen: 0,
            center_cents: 0.0,
            alignments: &UNSORTED,
        }])
        .unwrap_err(), BlueAxisMapError::PositionsNotAscending { n_gen: 0 });

        static ZERO_RATIO: [BlueAxisAlignment; 2] = [
            BlueAxisAlignment {
                position: -1.0,
                target: BlueAxisTarget::Ratio { num: 0, den: 7 },
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: 1.0,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
        ];
        assert_eq!(BlueAxisEvaluator::from_maps(&[BlueAxisClassMap {
            n_gen: 0,
            center_cents: 0.0,
            alignments: &ZERO_RATIO,
        }])
        .unwrap_err(), BlueAxisMapError::RatioInvalid { n_gen: 0, num: 0, den: 7 });

        static SORTED: [BlueAxisAlignment; 2] = [
            BlueAxisAlignment {
                position: -0.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: 0.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
        ];
        let dup = BlueAxisClassMap {
            n_gen: 3,
            center_cents: 100.0,
            alignments: &SORTED,
        };
        let duplicate = BlueAxisEvaluator::from_maps(&[dup, dup]).unwrap_err();
        assert_eq!(duplicate, BlueAxisMapError::DuplicateClass { n_gen: 3 });
        assert_eq!(duplicate.to_string(), "duplicate Blue Axis class n_gen 3");

        static OUT_OF_RANGE: [BlueAxisAlignment; 2] = [
            BlueAxisAlignment {
                position: -1.5,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
            BlueAxisAlignment {
                position: 0.0,
                target: BlueAxisTarget::TemperedCenter,
                delta_cents: 0.0,
            },
        ];
        assert_eq!(BlueAxisEvaluator::from_maps(&[BlueAxisClassMap {
            n_gen: 0,
            center_cents: 0.0,
            alignments: &OUT_OF_RANGE,
        }])
        .unwrap_err(), BlueAxisMapError::PositionOutOfRange { n_gen: 0, value: -1.5, min: -1.0, max: 1.0 });
    }
}
