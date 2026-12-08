// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! How `melo-api` turns the errors of `melo-sound` and `dt-tuning` into
//! [`ApiError`]s: one `From` per core error type, each an exhaustive `match`
//! with no wildcard arm, so that the compiler refuses a core error without a
//! code (`KERN-003`). The message is the core error's `Display` sentence.

use dt_tuning::blue_axis::BlueAxisMapError;
use dt_tuning::{DtTuningError, Dtf0JiMapError, Dtf0NoteOutsideTable};
use melo_sound::{MeloSoundDiagnostic, MeloSoundError, MeloSoundFault};
use serde_json::Value;

use crate::error::{api_error, json_unreadable, ApiError, ApiErrorCode};

/// A number as a field: the shortest decimal that reads back as the same
/// `f32`, or `null` when the number is not finite.
pub(crate) fn number(value: f32) -> Value {
    if value.is_finite() {
        value.to_string().parse::<f64>().map(Value::from).unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}

/// A `f64` as a field, or `null` when it is not finite.
fn number64(value: f64) -> Value {
    serde_json::Number::from_f64(value).map(Value::Number).unwrap_or(Value::Null)
}

impl From<DtTuningError> for ApiError {
    fn from(error: DtTuningError) -> Self {
        let message = error.to_string();
        match error {
            DtTuningError::PeriodNotPositive { value } => {
                api_error!(TuningPeriodNotPositive, message; value: number64(value))
            }
            DtTuningError::GeneratorNegative { value } => {
                api_error!(TuningGeneratorNegative, message; value: number64(value))
            }
            DtTuningError::ReferenceNotPositive { value } => {
                api_error!(TuningReferenceNotPositive, message; value: number64(value))
            }
            DtTuningError::ToneDiamondOutOfRange { name, value, min, max } => api_error!(
                TuningToneDiamondOutOfRange, message;
                name: name, value: number(value), min: number(min), max: number(max)
            ),
            DtTuningError::ToneDiamondOutsideDiamond { x, y } => {
                api_error!(TuningToneDiamondOutsideDiamond, message; x: number(x), y: number(y))
            }
        }
    }
}

impl From<Dtf0NoteOutsideTable> for ApiError {
    fn from(error: Dtf0NoteOutsideTable) -> Self {
        api_error!(TuningNoteOutsideTable, error.to_string(); note: error.note)
    }
}

impl From<BlueAxisMapError> for ApiError {
    fn from(error: BlueAxisMapError) -> Self {
        let message = error.to_string();
        match error {
            BlueAxisMapError::DuplicateClass { n_gen } => {
                api_error!(TuningBlueAxisMapDuplicateClass, message; n_gen: n_gen)
            }
            BlueAxisMapError::CenterNotFinite { n_gen } => {
                api_error!(TuningBlueAxisMapCenterNotFinite, message; n_gen: n_gen)
            }
            BlueAxisMapError::TooFewAlignments { n_gen } => {
                api_error!(TuningBlueAxisMapTooFewAlignments, message; n_gen: n_gen)
            }
            BlueAxisMapError::PositionOutOfRange { n_gen, value, min, max } => api_error!(
                TuningBlueAxisMapPositionOutOfRange, message;
                n_gen: n_gen, value: number64(value), min: number64(min), max: number64(max)
            ),
            BlueAxisMapError::PositionsNotAscending { n_gen } => {
                api_error!(TuningBlueAxisMapPositionsNotAscending, message; n_gen: n_gen)
            }
            BlueAxisMapError::RatioInvalid { n_gen, num, den } => {
                api_error!(TuningBlueAxisMapRatioInvalid, message; n_gen: n_gen, num: num, den: den)
            }
        }
    }
}

/// A temperament's just-intonation table refused: the reasons carry the
/// temperament's name when the caller knows it.
fn ji_map_error(temperament: Option<String>, error: Dtf0JiMapError, message: String) -> ApiError {
    let temperament = temperament.unwrap_or_default();
    match error {
        Dtf0JiMapError::PrimeMapRowsDependent => {
            api_error!(SoundTemperamentPrimeMapRowsDependent, message; temperament: temperament)
        }
        Dtf0JiMapError::PrimeMapCommaWithoutThreeOrFive => {
            api_error!(SoundTemperamentPrimeMapCommaUnusable, message; temperament: temperament)
        }
    }
}

impl From<Dtf0JiMapError> for ApiError {
    fn from(error: Dtf0JiMapError) -> Self {
        ji_map_error(None, error, error.to_string())
    }
}

/// One fault of a MeloPresto Sound as a refusal with its own code.
pub(crate) fn diagnostic_error(diagnostic: &MeloSoundDiagnostic) -> ApiError {
    let path = diagnostic.path.as_str();
    let message = diagnostic.message.clone();
    match &diagnostic.fault {
        MeloSoundFault::Missing => api_error!(SoundValueMissing, message; path: path),
        MeloSoundFault::NotFinite => api_error!(SoundValueNotFinite, message; path: path),
        MeloSoundFault::OutOfRange { value, min, max } => api_error!(
            SoundValueOutOfRange, message;
            path: path, value: number(*value), min: number(*min), max: number(*max)
        ),
        MeloSoundFault::Exceeds { value, other_path, other } => api_error!(
            SoundValueExceedsOther, message;
            path: path, value: number(*value), other_path: other_path, other: number(*other)
        ),
        MeloSoundFault::PrimeLimitOutOfRange { value, min, max } => api_error!(
            SoundPrimeLimitOutOfRange, message;
            path: path, value: value, min: min, max: max
        ),
        MeloSoundFault::EnvelopeMissing => api_error!(SoundEnvelopeMissing, message; path: path),
        MeloSoundFault::ToneDiamondOutOfRange { value, min, max } => api_error!(
            SoundToneDiamondOutOfRange, message;
            path: path, value: number(*value), min: number(*min), max: number(*max)
        ),
    }
}

impl From<MeloSoundError> for ApiError {
    fn from(error: MeloSoundError) -> Self {
        let message = error.to_string();
        match error {
            MeloSoundError::SoundUnreadable(parse) => {
                json_unreadable(ApiErrorCode::SoundFileUnreadable, &parse, message)
            }
            MeloSoundError::BodyUnreadable(parse) => {
                json_unreadable(ApiErrorCode::SoundBodyFileUnreadable, &parse, message)
            }
            MeloSoundError::TemperamentUnreadable(parse) => {
                json_unreadable(ApiErrorCode::SoundTemperamentFileUnreadable, &parse, message)
            }
            MeloSoundError::LibraryTextUnreadable(parse) => {
                json_unreadable(ApiErrorCode::SoundLibraryTextUnreadable, &parse, message)
            }
            MeloSoundError::LibraryTextMemberInvalid { name } => {
                api_error!(SoundLibraryTextMemberInvalid, message; name: name)
            }
            MeloSoundError::SoundUnwritable(_) => {
                api_error!(SoundFileUnwritable, message.clone(); detail: message)
            }
            MeloSoundError::TemperamentPrimeMapShape { temperament } => {
                api_error!(SoundTemperamentPrimeMapShape, message; temperament: temperament)
            }
            MeloSoundError::TemperamentJiMap { temperament, error } => {
                ji_map_error(Some(temperament), error, message)
            }
            MeloSoundError::TemperamentCommaMissing => api_error!(SoundTemperamentCommaMissing, message),
            MeloSoundError::TemperamentCommaShape { length } => {
                api_error!(SoundTemperamentCommaShape, message; length: length)
            }
            MeloSoundError::NoTemperamentWithExactDefinition => {
                api_error!(SoundTemperamentNoExactMatch, message)
            }
            MeloSoundError::LatticeOutOfRange { name, value, min, max } => api_error!(
                TuningLatticeOutOfRange, message;
                name: name, value: value, min: min, max: max
            ),
            MeloSoundError::Tuning(error) => error.into(),
            MeloSoundError::NoteOutsideTable(error) => error.into(),
            MeloSoundError::BlueAxisMap(error) => error.into(),
            MeloSoundError::NotFinite { path } => api_error!(SoundValueNotFinite, message; path: path),
            MeloSoundError::LiveParameterOutOfRange { path, value, min, max } => api_error!(
                SoundValueOutOfRange, message;
                path: path, value: number(value), min: number(min), max: number(max)
            ),
            MeloSoundError::PrimeLimitOutOfRange { path, value, min, max } => api_error!(
                SoundPrimeLimitOutOfRange, message;
                path: path, value: number(value), min: number(min), max: number(max)
            ),
            MeloSoundError::UnknownExciterMode { text } => {
                api_error!(SoundExciterModeUnknown, message; text: text)
            }
            MeloSoundError::NoInstrument => api_error!(SoundInstrumentNoneLoaded, message),
            MeloSoundError::NoTemperament => api_error!(SoundTemperamentNoneLoaded, message),
            MeloSoundError::SampleRateOutOfRange { value, min, max } => api_error!(
                SoundSampleRateOutOfRange, message;
                value: number(value), min: number(min), max: number(max)
            ),
            MeloSoundError::MasterGainInvalid { value } => {
                api_error!(SoundMasterGainInvalid, message; value: number(value))
            }
            MeloSoundError::UnknownInstrument { name } => {
                api_error!(SoundInstrumentUnknown, message; name: name)
            }
            MeloSoundError::SoundInvalid(diagnostics) => {
                let faults: Vec<Value> = diagnostics
                    .iter()
                    .map(|diagnostic| {
                        let fault = diagnostic_error(diagnostic);
                        serde_json::from_str(&fault.to_json()).unwrap_or(Value::Null)
                    })
                    .collect();
                api_error!(SoundFileInvalid, message; faults: faults)
            }
            MeloSoundError::UnknownTemperament { path, name, .. } => {
                api_error!(SoundTemperamentUnknown, message; path: path, name: name)
            }
            MeloSoundError::UnknownBody { path, name, .. } => {
                api_error!(SoundBodyUnknown, message; path: path, name: name)
            }
            MeloSoundError::PreparedOutOfRange { name, value, min, max } => api_error!(
                SoundPreparedTuningOutOfRange, message;
                name: name, value: number(value), min: number(min), max: number(max)
            ),
            MeloSoundError::NumberWrittenAsList { path } => {
                api_error!(SoundValueWrittenAsList, message; path: path)
            }
            MeloSoundError::UnknownParameter { id } => {
                api_error!(SoundParameterUnknown, message; id: id)
            }
            MeloSoundError::ToneDiamondOutsideDiamond { x, min, max, .. } => api_error!(
                SoundValueOutOfRange, message;
                path: melo_sound::TONE_DIAMOND_X.id, value: number(x), min: number(min), max: number(max)
            ),
            MeloSoundError::UnknownArousalComponent { id } => {
                api_error!(SoundArousalComponentUnknown, message; id: id)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_melo_sound_json_str, validate_melo_sound, ModalEngine};
    /// The three lists as the sound-library text the Kernel reads.
    fn library_text(temperaments: &[&str], bodies: &[&str], sounds: &[&str]) -> String {
        let sounds = sounds
            .iter()
            .enumerate()
            .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
            .collect::<Vec<_>>();
        serde_json::json!({"temperaments": temperaments, "bodies": bodies, "sounds": sounds}).to_string()
    }


    fn library_engine() -> ModalEngine {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library/");
        let read = |dir: &str, suffix: &str| -> Vec<String> {
            let mut paths: Vec<_> = std::fs::read_dir(format!("{root}{dir}"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.to_string_lossy().ends_with(suffix))
                .collect();
            paths.sort();
            paths.iter().map(|path| std::fs::read_to_string(path).unwrap()).collect()
        };
        let temperaments = read("temperaments", ".temperament.json");
        let bodies = read("bodies", ".body.json");
        let sounds = read("sounds", ".melosound");
        fn refs(texts: &[String]) -> Vec<&str> {
            texts.iter().map(String::as_str).collect()
        }
        ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &refs(&sounds))).unwrap()
    }

    #[test]
    fn a_snapshot_no_temperament_of_the_library_has_is_refused() {
        let tuning = crate::DtTuningDto {
            generator_cents: 700.0,
            period_cents: 1200.0,
            reference_tone_hz: 293.6647679174076,
            tone_diamond_x: 0.0,
            tone_diamond_y: 0.0,
        };
        let mut engine = library_engine();
        let syntonic = crate::syntonic_realtime_snapshot(tuning, 1, 11).unwrap();
        assert!(crate::prepare_modal_realtime_snapshot(&mut engine, syntonic.clone()).is_ok());
        let mut definition = syntonic.definition;
        definition.comma_monzos = vec![[-4, 4, -1, 1, 0]];
        let other = crate::create_realtime_snapshot(definition, tuning, 1).unwrap();
        let error = crate::prepare_modal_realtime_snapshot(&mut engine, other).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundTemperamentNoExactMatch);
        assert_eq!(error.code().text(), "sound.temperament.no_exact_match");
        assert_eq!(
            error.message(),
            "no temperament of the sound library has the snapshot's exact definition"
        );
    }

    #[test]
    fn the_sound_production_component_refuses_with_a_code_and_its_values() {
        let mut engine = library_engine();

        let error = engine.set_param_f32("fx.reverb.mix", f32::NAN).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundValueNotFinite);
        assert_eq!(error.field("path"), Some(&Value::from("fx.reverb.mix")));
        assert_eq!(error.message(), "fx.reverb.mix must be finite");

        let error = engine.set_param_f32("no.such.parameter", 1.0).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundParameterUnknown);
        assert_eq!(error.field("id"), Some(&Value::from("no.such.parameter")));

        let error = engine.set_sample_rate(7_999.0).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundSampleRateOutOfRange);
        assert_eq!(error.field("value"), Some(&Value::from(7999.0)));
        assert_eq!(error.field("min"), Some(&Value::from(8000.0)));
        assert_eq!(error.message(), "sample rate 7999 outside the supported 8000..=192000 Hz range");

        let error = engine.set_instrument("no-such-sound").unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundInstrumentUnknown);
        assert_eq!(error.field("name"), Some(&Value::from("no-such-sound")));

        let error = engine.set_body_model("NO SUCH BODY").unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundBodyUnknown);
        assert_eq!(error.message(), "unknown body.model: NO SUCH BODY");

        let error = engine.set_exciter_mode(" Banjo ").unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundExciterModeUnknown);
        assert_eq!(error.field("text"), Some(&Value::from(" Banjo ")));

        let error = engine.set_prime_limit(1.5).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundPrimeLimitOutOfRange);
        assert_eq!(error.field("value"), Some(&Value::from(1.5)));

        let error = engine.note_on_2032_auto(u16::MAX, 0.5).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::TuningNoteOutsideTable);
        assert_eq!(error.field("note"), Some(&Value::from(65535)));

        let error = engine.realtime_note_on_2032(50, 0.5, 1, 0, 1).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::RealtimeVoiceTokenZero);

        let error = engine.set_live_melo_sound_json("nonsense").unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundFileUnreadable);
        assert_eq!(error.field("line"), Some(&Value::from(1)));
    }

    #[test]
    fn a_live_sound_that_breaks_the_rules_lists_each_fault_with_its_code() {
        let mut engine = library_engine();
        let mut sound: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../../Sounds/library/sounds/harpsichord.melosound"
            ))
            .unwrap(),
        )
        .unwrap();
        sound["global"]["volume"] = Value::from(2.0);
        let error = engine.set_live_melo_sound_json(&sound.to_string()).unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundFileInvalid);
        assert_eq!(error.message(), "global.volume: volume must be between 0 and 1");
        let faults = error.field("faults").and_then(Value::as_array).unwrap();
        assert_eq!(faults[0]["code"], "sound.value.out_of_range");
        assert_eq!(faults[0]["fields"]["path"], "global.volume");
        assert_eq!(faults[0]["fields"]["value"], 2.0);
        assert_eq!(faults[0]["fields"]["max"], 1.0);
    }

    #[test]
    fn a_sound_file_fault_keeps_its_path_and_message_and_gains_a_code() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/sounds/harpsichord.melosound"
        ))
        .unwrap();
        let mut sound = read_melo_sound_json_str(&text).unwrap();
        sound.tuning.period_cents = 3000.0;
        let diagnostics = validate_melo_sound(&sound).unwrap_err();
        assert_eq!(diagnostics.len(), 1);
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic.code, "sound.value.out_of_range");
        assert_eq!(diagnostic.path, "tuning.period_cents");
        assert_eq!(diagnostic.message, "period cents must be between 1 and 2400");
        assert_eq!(diagnostic.fields["value"], 3000.0);
        assert_eq!(diagnostic.fields["min"], 1.0);
        assert_eq!(diagnostic.fields["max"], 2400.0);

        let error = read_melo_sound_json_str("{").unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundFileUnreadable);
    }

    type Get = fn(&ModalEngine) -> f32;
    type Set = fn(&mut ModalEngine, f32) -> Result<(), ApiError>;

    /// One live control of each kind: a tuning number, a resonator number,
    /// an exciter number and an expression control.
    fn one_control_of_each_kind() -> [(&'static str, f32, f32, Get, Set); 4] {
        [
            (
                "tuning.period_cents",
                1.0,
                2400.0,
                |e| e.tuning_period_cents().unwrap(),
                |e, v| e.set_tuning_period_cents(v),
            ),
            ("resonator.brightness", 0.0, 200.0, |e| e.brightness().unwrap(), |e, v| e.set_brightness(v)),
            (
                "exciter.impact_hardness",
                0.0,
                100.0,
                |e| e.impact_hardness().unwrap(),
                |e, v| e.set_impact_hardness(v),
            ),
            ("expression_axis.arousal", -1.0, 1.0, |e| e.arousal().unwrap(), |e, v| e.set_arousal(v)),
        ]
    }

    #[test]
    fn a_live_control_set_outside_its_range_is_refused_and_changes_nothing() {
        for (path, min, max, get, set) in one_control_of_each_kind() {
            for value in [max + 1.0, min - 1.0] {
                let mut engine = library_engine();
                engine.set_instrument("Harpsichord").unwrap();
                let before = get(&engine);
                let error = set(&mut engine, value).expect_err(path);
                assert_eq!(error.code(), ApiErrorCode::SoundValueOutOfRange, "{path} {value}");
                assert_eq!(error.field("path"), Some(&Value::from(path)));
                assert_eq!(error.field("value"), Some(&number(value)));
                assert_eq!(error.field("min"), Some(&number(min)));
                assert_eq!(error.field("max"), Some(&number(max)));
                assert_eq!(error.message(), format!("{path} {value} is outside its range {min}..={max}"));
                assert_eq!(get(&engine).to_bits(), before.to_bits(), "{path} changed by {value}");
            }
        }
    }

    #[test]
    fn a_tuning_snapshot_with_one_number_outside_its_range_changes_nothing() {
        let mut engine = library_engine();
        engine.set_instrument("Harpsichord").unwrap();
        let generator = engine.tuning_generator_cents().unwrap();
        let error = engine
            .set_tuning_snapshot("syntonic", 650.0, 3000.0, 293.66, 2.0, 0.0, 0.0)
            .unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::SoundValueOutOfRange);
        assert_eq!(error.field("path"), Some(&Value::from("tuning.period_cents")));
        assert_eq!(engine.tuning_generator_cents().unwrap(), generator);
    }

    #[test]
    fn a_live_control_accepts_each_of_its_limits() {
        for (path, min, max, get, set) in one_control_of_each_kind() {
            for value in [min, max] {
                let mut engine = library_engine();
                engine.set_instrument("Harpsichord").unwrap();
                set(&mut engine, value).unwrap_or_else(|error| panic!("{path} {value}: {error:?}"));
                assert_eq!(get(&engine), value, "{path}");
            }
        }
    }

    #[test]
    fn a_tuning_refusal_carries_the_refused_number() {
        let error = ApiError::from(DtTuningError::ToneDiamondOutsideDiamond { x: 10.0, y: 80.0 });
        assert_eq!(error.code(), ApiErrorCode::TuningToneDiamondOutsideDiamond);
        assert_eq!(error.fields_json(), r#"{"x":10.0,"y":80.0}"#);
        assert_eq!(error.message(), "Tone Diamond point lies outside the diamond");
        let error = ApiError::from(MeloSoundError::TemperamentJiMap {
            temperament: "Syntonic".into(),
            error: Dtf0JiMapError::PrimeMapRowsDependent,
        });
        assert_eq!(error.code(), ApiErrorCode::SoundTemperamentPrimeMapRowsDependent);
        assert_eq!(
            error.message(),
            "temperament Syntonic: a prime map's period row and generator row must be independent"
        );
    }
}
