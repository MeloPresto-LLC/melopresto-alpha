// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_api::{syntonic_realtime_snapshot,verify_prepared_realtime_snapshot,DtTuningDto};

#[test]
fn preparation_preserves_the_requested_state_and_explicit_float_precision() {
    let requested=syntonic_realtime_snapshot(DtTuningDto{period_cents:1200.1,generator_cents:700.1,reference_tone_hz:293.6647679174076,tone_diamond_x:0.123,tone_diamond_y:-0.231},17,11).unwrap();
    verify_prepared_realtime_snapshot(&requested,&requested).unwrap();
    let mut actual=requested.clone();
    actual.tuning.period_cents=f64::from(actual.tuning.period_cents as f32);
    actual.tuning.generator_cents=f64::from(actual.tuning.generator_cents as f32);
    actual.tuning.reference_tone_hz=f64::from(actual.tuning.reference_tone_hz as f32);
    verify_prepared_realtime_snapshot(&requested,&actual).unwrap();
    for field in 0..7 {
        let mut changed=actual.clone();
        match field {
            0=>changed.tuning.period_cents+=1.0,
            1=>changed.tuning.generator_cents+=1.0,
            2=>changed.tuning.reference_tone_hz+=1.0,
            3=>changed.tuning.tone_diamond_x+=0.01,
            4=>changed.tuning.tone_diamond_y+=0.01,
            5=>changed.revision+=1,
            _=>changed.effective_sequence+=1,
        }
        assert!(verify_prepared_realtime_snapshot(&requested,&changed).is_err(),"Changed field {field} was accepted");
    }
}
