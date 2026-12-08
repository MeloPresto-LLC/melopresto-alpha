// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_api::DtSnapshotDto;

use super::{new_staff_tuning, StatedTuning};
use crate::sound_library::JammerLibrary;

/// Only the unmodified factory tuning qualifies for the Score destination's standard D4.
pub(super) fn aligned_factory_state(
    library: &JammerLibrary,
    live: &DtSnapshotDto,
) -> Result<Option<DtSnapshotDto>, String> {
    let factory = StatedTuning::free_play(library)?;
    let (generator, period, reference) = new_staff_tuning()?;
    if live.definition != factory.state().definition
        || live.tuning != factory.state().tuning
        || live.tuning.period_cents != f64::from(period)
        || live.tuning.generator_cents != f64::from(generator)
        || live.tuning.reference_tone_hz == f64::from(reference)
    {
        return Ok(None);
    }
    let mut aligned = live.clone();
    aligned.tuning.reference_tone_hz = f64::from(reference);
    Ok(Some(aligned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_library::test_library;

    #[test]
    fn connecting_free_play_aligns_the_sounding_reference_to_the_kernel_staff() {
        let library = test_library();
        let factory = StatedTuning::free_play(library).unwrap();
        let before = factory.state().clone();
        let aligned = aligned_factory_state(library, &before).unwrap().unwrap();
        let (_, _, reference) = new_staff_tuning().unwrap();
        assert_ne!(before.tuning.reference_tone_hz, f64::from(reference));
        let mut expected = before;
        expected.tuning.reference_tone_hz = f64::from(reference);
        assert_eq!(aligned, expected);
    }

    #[test]
    fn connecting_preserves_a_performers_changed_reference_or_generator() {
        let library = test_library();
        let factory = StatedTuning::free_play(library).unwrap();
        let mut moved = factory.state().clone();
        moved.tuning.reference_tone_hz *= 2.0;
        assert!(aligned_factory_state(library, &moved).unwrap().is_none());
        moved = factory.state().clone();
        moved.tuning.generator_cents -= 3.0;
        assert!(aligned_factory_state(library, &moved).unwrap().is_none());
    }
}
