// SPDX-License-Identifier: MPL-2.0
#![allow(dead_code)]
use melo_staff::*;

/// The resolved reference of a timeline whose initial pitch name is
/// `(step, alter, octave)`, with no key change.
pub fn reference((step, alter, octave): (char, i32, i32)) -> ReferenceProjection {
    ReferenceTimeline::new(SpelledPitch::new(step, alter, octave).unwrap())
        .resolve(ScoreTime::new(0, 1).unwrap(), 700.0, 1200.0, &[]).unwrap()
}

pub fn relative(generator: f64, n_per: i32, n_gen: i32) -> ReferenceProjection {
    let mut timeline = ReferenceTimeline::new(SpelledPitch::new('D', 0, 4).unwrap());
    let at = ScoreTime::new(1, 1).unwrap();
    timeline.set_change(at, LatticeDeltaV1 { n_per, n_gen }).unwrap();
    timeline.resolve(at, generator, 1200.0, &[]).unwrap()
}

pub fn state_from_configuration(text: &str) -> Result<MeloStaffStateV2, MeloStaffError> {
    let configuration: StaffConfigurationV3 = serde_json::from_str(text).unwrap_or_else(|error| panic!("test configuration: {error}"));
    let generator = configuration.generator_cents;
    StaffRequestV3::new(configuration, ReferenceTimeline::new(SpelledPitch::new('D', 0, 4)?), ScoreTime::new(0,1)?, generator, 1200.0, vec![])?.resolve()
}
