// SPDX-License-Identifier: MPL-2.0
//! A score states the Tone Diamond point beside the generator and the period
//! (owner decision 2026-11-17), and notation computes a note's frequency with
//! the calculation sound production uses (owner ruling 2026-11-14).
#![allow(non_snake_case)]
use dt_tuning::{lattice_frequency, DtTuning, Dtf0JiMap};
use melo_staff::*;

/// The syntonic temperament's just-intonation pitches, from the temperament
/// file's own prime map (the path `melo-sound` takes).
fn syntonic() -> Dtf0JiMap {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library/temperaments/syntonic.temperament.json");
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let row = |index: usize| -> [i32; 3] {
        let values: Vec<i32> = serde_json::from_value(file["prime_map_11limit"][index].clone()).unwrap();
        [values[0], values[1], values[2]]
    };
    Dtf0JiMap::from_prime_map(row(0), row(1)).unwrap()
}

fn configuration(generator: f64, point: Option<ToneDiamondPointV1>) -> StaffConfigurationV3 {
    let mut configuration = StaffConfigurationV3::standard_diatonic(0).unwrap();
    configuration.generator_cents = generator;
    configuration.tone_diamond = point;
    configuration
}

fn zero() -> ScoreTime {
    ScoreTime::new(0, 1).unwrap()
}

fn request(generator: f64, point: Option<ToneDiamondPointV1>) -> StaffRequestV3 {
    StaffRequestV3::from_timeline(
        &[StaffConfigurationAt { at: zero(), configuration: configuration(generator, point) }],
        ReferenceTimeline::new(SpelledPitch::new('D', 0, 4).unwrap()),
        zero(),
    )
    .unwrap()
}

const GENERATORS: [f64; 5] = [685.8, 696.5784284662087, 700.0, 4800.0 / 7.0 + 0.001, 719.9];

#[test]
fn no_point_or_a_point_on_the_horizontal_axis_sounds_exactly_as_the_regular_temperament() {
    let table = syntonic();
    for generator in GENERATORS {
        let plain = request(generator, None).resolve().unwrap();
        let level = request(generator, Some(ToneDiamondPointV1 { x: 37.5, y: 0.0 })).resolve().unwrap();
        let reference = plain.reference_frequency_hz();
        for nPer in -2..=3 {
            for nGen in -17..=17 {
                let Ok(found) = plain.note_sounding_pitch(nPer, nGen, &table) else { continue };
                // The regular temperament's pitch, written out as the
                // notation side computed it before it called the sound side.
                let regular = reference * 2f64.powf((f64::from(nPer) * 1200.0 + f64::from(nGen) * generator) / 1200.0);
                assert_eq!(found.frequency_hz.to_bits(), regular.to_bits(), "{generator} ({nPer}, {nGen})");
                let flat = level.note_sounding_pitch(nPer, nGen, &table).unwrap();
                assert_eq!(flat, found);
                // Without a stated point the table is never read.
                assert_eq!(plain.note_sounding_pitch(nPer, nGen, &Dtf0JiMap::default()).unwrap(), found);
            }
        }
    }
}

#[test]
fn a_stated_point_pulls_each_note_exactly_as_the_sound_side_does() {
    let table = syntonic();
    for (generator, x, y) in [(696.5784284662087, 60.0, 40.0), (700.0, 50.0, -80.0), (702.0, 50.0, 100.0)] {
        let point = ToneDiamondPointV1 { x, y };
        let state = request(generator, Some(point)).resolve().unwrap();
        assert_eq!(state.tone_diamond, Some(point));
        let tuning = DtTuning::new(1200.0, generator, state.reference_frequency_hz(), x, y).unwrap();
        assert_eq!(state.dt_tuning().unwrap(), tuning);
        let mut pulled = 0;
        for (nPer, nGen) in [(0, 0), (0, 1), (1, -2), (-1, 2), (0, 3), (1, -3), (0, 4), (2, -6)] {
            let found = state.note_sounding_pitch(nPer, nGen, &table).unwrap();
            let sound = lattice_frequency(nPer as i16, nGen as i16, &tuning, &table);
            assert_eq!(found.frequency_hz.to_bits(), sound.f0_hz.to_bits(), "({nPer}, {nGen})");
            let regular = state.reference_frequency_hz() * 2f64.powf((f64::from(nPer) * 1200.0 + f64::from(nGen) * generator) / 1200.0);
            if (found.frequency_hz - regular).abs() > 1e-9 {
                pulled += 1;
            }
            // The reverse searches find the pulled note again.
            assert_eq!(state.note_continuation_for_frequency(found.frequency_hz, &table).unwrap().nGen, nGen);
            assert!(state.key_number_pitch_candidates(found.key_number, &table).unwrap().iter().any(|c| (c.nPer, c.nGen) == (nPer, nGen)));
        }
        // The just pitch at a position is the midpoint of the two simplest
        // ratios there, so a note that lands near it moves only a little.
        assert!(pulled >= 5, "a stated y pulls the notes toward just intonation ({pulled} pulled)");
        let third = state.note_sounding_pitch(0, 4, &table).unwrap().frequency_hz;
        let regular_third = state.reference_frequency_hz() * 2f64.powf(4.0 * generator / 1200.0);
        assert!((1200.0 * (third / regular_third).log2()).abs() > 1.0);
    }
}

#[test]
fn a_point_outside_the_diamond_is_refused() {
    for (x, y) in [(10.0, 60.0), (95.0, -20.0), (-1.0, 0.0), (50.0, 101.0), (f32::NAN, 0.0)] {
        let refused = configuration(700.0, Some(ToneDiamondPointV1 { x, y }));
        assert!(matches!(refused.validate(), Err(MeloStaffError::Tuning { .. })), "({x}, {y})");
    }
    configuration(700.0, Some(ToneDiamondPointV1 { x: 50.0, y: 100.0 })).validate().unwrap();
    configuration(700.0, Some(ToneDiamondPointV1 { x: 0.0, y: 0.0 })).validate().unwrap();
}

#[test]
fn the_configuration_and_the_request_carry_the_point_only_when_it_is_stated() {
    let plain = configuration(700.0, None);
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("tone_diamond"));
    assert_eq!(serde_json::from_str::<StaffConfigurationV3>(&text).unwrap(), plain);
    let stated = configuration(700.0, Some(ToneDiamondPointV1 { x: 62.5, y: -35.25 }));
    let value = serde_json::to_value(&stated).unwrap();
    assert_eq!(value["tone_diamond"], serde_json::json!({"x": 62.5, "y": -35.25}));
    assert_eq!(serde_json::from_value::<StaffConfigurationV3>(value).unwrap(), stated);
    let request = request(700.0, stated.tone_diamond);
    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["initial_tone_diamond"], serde_json::json!({"x": 62.5, "y": -35.25}));
    assert_eq!(serde_json::from_value::<StaffRequestV3>(value).unwrap(), request);
    assert!(!serde_json::to_string(&self::request(700.0, None)).unwrap().contains("tone_diamond"));
}

#[test]
fn a_change_of_point_starts_a_new_tuning_and_holds_from_its_time() {
    let point = ToneDiamondPointV1 { x: 50.0, y: 60.0 };
    let one = ScoreTime::new(1, 1).unwrap();
    let history = [
        StaffConfigurationAt { at: zero(), configuration: configuration(700.0, None) },
        StaffConfigurationAt { at: one, configuration: configuration(700.0, Some(point)) },
    ];
    let timeline = ReferenceTimeline::new(SpelledPitch::new('D', 0, 4).unwrap());
    let before = StaffRequestV3::from_timeline(&history, timeline.clone(), ScoreTime::new(1, 2).unwrap()).unwrap();
    assert_eq!(before.tunings, vec![TuningAt { at: one, generator_cents: 700.0, period_cents: 1200.0, tone_diamond: Some(point) }]);
    assert_eq!(before.initial_tone_diamond, None);
    assert_eq!(before.resolve().unwrap().tone_diamond, None);
    let after = StaffRequestV3::from_timeline(&history, timeline, ScoreTime::new(3, 2).unwrap()).unwrap();
    assert_eq!(after.resolve().unwrap().tone_diamond, Some(point));
    // A configuration that disagrees with the point in effect is refused.
    let mut stale = after.clone();
    stale.configuration.tone_diamond = None;
    assert!(stale.resolve().is_err());
    let mut stale = before.clone();
    stale.configuration.tone_diamond = Some(point);
    assert!(stale.resolve().is_err());
    // Two contexts of the same timeline but different points are not one
    // indicator boundary.
    let mut other = before.clone();
    other.tunings[0].tone_diamond = Some(ToneDiamondPointV1 { x: 50.0, y: 20.0 });
    assert!(before.validate_indicator_destination(&other).is_err());
}

#[test]
fn whole_work_retuning_keeps_the_stated_point() {
    let point = ToneDiamondPointV1 { x: 40.0, y: -30.0 };
    let mut request = request(700.0, Some(point));
    request.retune(696.5784284662087).unwrap();
    assert_eq!(request.configuration.tone_diamond, Some(point));
    assert_eq!(request.initial_tone_diamond, Some(point));
    assert_eq!(request.resolve().unwrap().tone_diamond, Some(point));
}
