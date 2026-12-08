#![allow(non_snake_case)]

use dt_lattice::LatticeVec;
use melo_intervals::Interval;
use melo_note_class::{NoteClass, OutOfScope};
use melo_octave::P8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleError {
    Empty,
    DegenerateStep { index: usize },
    DoesNotClose { sum: LatticeVec },
    UnknownInterval { label: String },
    OutOfScope { nGen: i32 },
}

impl std::fmt::Display for ScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("a scale needs at least one step"),
            Self::DegenerateStep { index } => write!(f, "scale step {index} is a unison"),
            Self::DoesNotClose { sum } => write!(
                f,
                "the scale steps sum to (nPer = {}, nGen = {}), not to one period (P8)",
                sum.nPer, sum.nGen
            ),
            Self::UnknownInterval { label } => write!(f, "unknown interval label: {label}"),
            Self::OutOfScope { nGen } => std::fmt::Display::fmt(&OutOfScope { nGen: *nGen }, f),
        }
    }
}

impl From<OutOfScope> for ScaleError {
    fn from(value: OutOfScope) -> Self {
        Self::OutOfScope { nGen: value.nGen }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scale {
    cycle: Vec<Interval>,
    name: Option<&'static str>,
}

impl Scale {
    pub fn from_cycle(
        cycle: Vec<Interval>,
        name: Option<&'static str>,
    ) -> Result<Self, ScaleError> {
        if cycle.is_empty() {
            return Err(ScaleError::Empty);
        }

        let mut sum = LatticeVec::new(0, 0);
        for (index, interval) in cycle.iter().enumerate() {
            if interval.vector().is_unison() {
                return Err(ScaleError::DegenerateStep { index });
            }
            sum = sum + interval.vector();
        }

        if sum != P8 {
            return Err(ScaleError::DoesNotClose { sum });
        }

        Ok(Self { cycle, name })
    }

    pub fn from_interval_labels(
        labels: &[&str],
        name: Option<&'static str>,
    ) -> Result<Self, ScaleError> {
        let mut cycle = Vec::with_capacity(labels.len());
        for label in labels {
            let interval =
                Interval::from_label(label).ok_or_else(|| ScaleError::UnknownInterval {
                    label: (*label).to_string(),
                })?;
            cycle.push(interval);
        }
        Self::from_cycle(cycle, name)
    }

    pub fn diatonic() -> Self {
        Self::from_interval_labels(
            &["M2", "m2", "M2", "M2", "M2", "m2", "M2"],
            Some("diatonic"),
        )
        .expect("catalog scale closes at P8")
    }

    pub fn major_pentatonic() -> Self {
        Self::from_interval_labels(&["M2", "m3", "M2", "m3", "M2"], Some("major-pentatonic"))
            .expect("catalog scale closes at P8")
    }

    pub fn harmonic_minor() -> Self {
        Self::from_interval_labels(
            &["M2", "m2", "A2", "m2", "M2", "m2", "M2"],
            Some("harmonic-minor"),
        )
        .expect("catalog scale closes at P8")
    }

    /// The JiMS Double Harmonic Minor (owner ruling 2026-08-17): the two-A2
    /// scale centred on Re — Re Me Fi So La Te Di; cycle written from Re.
    pub fn double_harmonic_minor() -> Self {
        Self::from_interval_labels(
            &["m2", "A2", "m2", "M2", "m2", "A2", "m2"],
            Some("double-harmonic-minor"),
        )
        .expect("catalog scale closes at P8")
    }

    pub fn blues_hexatonic() -> Self {
        Self::from_interval_labels(
            &["m3", "M2", "A1", "m2", "m3", "M2"],
            Some("blues-hexatonic"),
        )
        .expect("catalog scale closes at P8")
    }

    pub fn cardinality(&self) -> usize {
        self.cycle.len()
    }

    pub fn cycle(&self) -> &[Interval] {
        &self.cycle
    }

    pub fn name(&self) -> Option<&'static str> {
        self.name
    }

    pub fn rotate(&self, amount: usize) -> Self {
        let len = self.cycle.len();
        let amount = amount % len;
        let mut cycle = self.cycle[amount..].to_vec();
        cycle.extend_from_slice(&self.cycle[..amount]);
        Self {
            cycle,
            name: self.name,
        }
    }

    pub fn note_classes_anchored_at(
        &self,
        anchor: NoteClass,
    ) -> Result<Vec<NoteClass>, ScaleError> {
        let mut out = Vec::with_capacity(self.cycle.len());
        let mut nGen = anchor.nGen();
        for interval in &self.cycle {
            out.push(NoteClass::from_nGen(nGen)?);
            nGen += interval.vector().nGen;
        }
        Ok(out)
    }

    pub fn note_classes_centered_on_re(&self) -> Result<Vec<NoteClass>, ScaleError> {
        let re = NoteClass::from_nGen(0)?;
        let mut best: Option<(i32, Vec<NoteClass>)> = None;
        let mut first_error: Option<ScaleError> = None;

        for rotation in 0..self.cycle.len() {
            let rotated = self.rotate(rotation);
            // A rotation that walks outside the 35-name scope is simply not
            // a candidate; only fail when every rotation is out of scope.
            let classes = match rotated.note_classes_anchored_at(re) {
                Ok(classes) => classes,
                Err(error) => {
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            let imbalance = classes.iter().map(|class| class.nGen()).sum::<i32>().abs();

            match &best {
                None => best = Some((imbalance, classes)),
                Some((best_imbalance, _)) if imbalance < *best_imbalance => {
                    best = Some((imbalance, classes))
                }
                _ => {}
            }
        }

        match best {
            Some((_, classes)) => Ok(classes),
            None => Err(first_error.expect("non-empty scale has at least one rotation")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diatonic_cycle_closes_at_p8() {
        let scale = Scale::diatonic();
        assert_eq!(scale.cardinality(), 7);
    }

    #[test]
    fn invalid_scale_that_misses_the_octave_is_rejected() {
        let err = Scale::from_interval_labels(&["M2", "M2"], Some("bad")).unwrap_err();
        assert!(matches!(err, ScaleError::DoesNotClose { .. }));
    }

    #[test]
    fn diatonic_display_is_centered_on_re() {
        let classes = Scale::diatonic()
            .note_classes_centered_on_re()
            .unwrap()
            .into_iter()
            .map(|class| class.nGen())
            .collect::<Vec<_>>();

        assert_eq!(classes, [0, 2, -3, -1, 1, 3, -2]);
    }

    #[test]
    fn major_pentatonic_display_stays_inside_the_five_note_band() {
        let mut classes = Scale::major_pentatonic()
            .note_classes_centered_on_re()
            .unwrap()
            .into_iter()
            .map(|class| class.nGen())
            .collect::<Vec<_>>();
        classes.sort_unstable();
        assert_eq!(classes, [-2, -1, 0, 1, 2]);
    }
}

#[cfg(test)]
mod centering_tests {
    use super::*;
    use melo_intervals::IntervalName;

    #[test]
    fn centering_skips_out_of_scope_rotations() {
        // Rotation 0 walks nGen past MAX_NGEN, but rotation 1 stays in
        // scope with perfect balance; the search must skip, not abort.
        let scale = Scale::from_cycle(
            vec![
                Interval::named(IntervalName::AugmentedSecond),
                Interval::named(IntervalName::AugmentedSecond),
                Interval::raw(LatticeVec::new(11, -18)),
            ],
            None,
        )
        .expect("closes at P8");
        let classes = scale
            .note_classes_centered_on_re()
            .expect("an in-scope rotation exists");
        assert_eq!(classes.iter().map(|class| class.nGen()).sum::<i32>(), 0);
    }
}
