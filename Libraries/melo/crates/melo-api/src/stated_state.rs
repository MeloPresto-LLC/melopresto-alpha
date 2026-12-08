// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! What a note would be under a stated state: its frequency, its partials, the
//! Reference Pitch after a lattice interval, the Blue Axis bend of its
//! note-class and the record of its start.
//!
//! The state may be hypothetical (an animation, a display, an analysis) or the
//! current tuning of a component that renders audio. It is read by reference
//! for the one call. These functions make no sound and keep nothing. Once a
//! temperament's data and the partials storage exist, a successful call asks
//! for no memory, so a component that renders audio outside the Kernel may
//! call them while it renders (`RT-001`). The Kernel's own sound-production
//! component (`ModalEngine`) computes its notes with the same core
//! arithmetic, so neither a display nor an outside sound producer can
//! disagree with it (`KERN-017`, owner decisions 2026-11-14).
use crate::error::{api_error, ApiError};
use crate::{DtSnapshotDto, ExportEventDto, ExpressionSnapshotDto};
use serde::{Deserialize, Serialize};

/// A temperament's data, prepared once from its temperament file. A
/// temperament does not change during a performance, so a caller may keep
/// this; the tuning state is what must be stated afresh for each call.
#[derive(Debug, Clone)]
pub struct TemperamentData {
    canonical_mapping: String,
    comma: [i32; 5],
    temperament: melo_sound::Temperament,
    ji_map: dt_tuning::Dtf0JiMap,
}

impl TemperamentData {
    /// Read a temperament file's text. The Kernel computes the temperament's
    /// just-intonation pitches from the file's own prime map, so the file is
    /// all a temperament needs.
    pub fn from_json(contents: &str) -> Result<Self, ApiError> {
        let resource: serde_json::Value =
            serde_json::from_str(contents).map_err(|e| crate::native_tuning::temperament_unreadable(&e))?;
        let temperament = melo_sound::read_temperament_str(contents).map_err(ApiError::from)?;
        let ji_map = temperament.ji_map().map_err(ApiError::from)?;
        Ok(Self {
            canonical_mapping: crate::native_tuning::mapping(&resource)?,
            comma: crate::native_tuning::comma(&temperament),
            temperament,
            ji_map,
        })
    }

    pub fn name(&self) -> &str {
        &self.temperament.name
    }
}

/// The stated state in the shape the core arithmetic reads today: the same
/// 32-bit numbers the sound-production component holds after it is prepared
/// with this state. The state is read where it stands, not copied.
///
/// This checks what the arithmetic reads: the five tuning numbers, and that
/// the state's temperament (its mapping, comma and prime limit) is the one
/// given. It does not re-derive the state's fingerprint; a caller that
/// receives a state from elsewhere checks it once with
/// [`crate::validate_realtime_snapshot`].
fn stated_tuning(
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
) -> Result<melo_sound::Tuning, ApiError> {
    crate::DtTuning::new(
        state.tuning.period_cents,
        state.tuning.generator_cents,
        state.tuning.reference_tone_hz,
        state.tuning.tone_diamond_x,
        state.tuning.tone_diamond_y,
    )
    .map_err(ApiError::from)?;
    if state.definition.canonical_mapping != temperament.canonical_mapping
        || !state.definition.comma_monzos.contains(&temperament.comma)
    {
        return Err(api_error!(TuningStatedStateTemperamentMismatch,
            "The stated tuning state belongs to a different temperament"));
    }
    let prime_limit = melo_sound::prime_limit_code(state.definition.prime_limit)
        .ok_or_else(|| {
            api_error!(RealtimePrimeLimitOutOfDomain, "Unsupported prime limit";
                value: state.definition.prime_limit)
        })?;
    Ok(melo_sound::Tuning {
        // The arithmetic reads the temperament's data, never its name.
        temperament: String::new(),
        generator_cents: state.tuning.generator_cents as f32,
        period_cents: state.tuning.period_cents as f32,
        prime_limit,
        reference_tone: state.tuning.reference_tone_hz as f32,
        tone_diamond: melo_sound::ToneDiamond::new(
            state.tuning.tone_diamond_x,
            state.tuning.tone_diamond_y,
        ),
    })
}

/// The pitch of a note, as a frequency, with the parts it is made of.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NoteFrequencyDto {
    /// The note's pitch in hertz.
    pub frequency_hz: f64,
    /// Period and generator steps from the Reference Pitch, in cents.
    pub tempered_cents: f64,
    /// The temperament's just-intonation value for this note, in cents, when
    /// the Tone Diamond's vertical coordinate pulls toward one.
    pub just_intonation_cents: Option<f64>,
    /// How far the note is pulled from the tempered to the just value, 0 to 1.
    pub just_intonation_weight: f64,
    /// Cents from the Reference Pitch after that pull.
    pub tuned_cents: f64,
}

/// The pitch, as a frequency in hertz, of the note at lattice position
/// `(nPer, nGen)` under `state`. A Blue Axis bend is a transitory effect and
/// is not part of a note's pitch, so it is not included. The result equals
/// [`crate::ModalEngine::note_frequency`] and the `f0_hz` of the note-on
/// reply of a component prepared with `state` (`KERN-019`).
#[allow(non_snake_case)]
pub fn note_frequency(
    nPer: i32,
    nGen: i32,
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
) -> Result<NoteFrequencyDto, ApiError> {
    lattice_note(nPer, nGen)?;
    let tuning = stated_tuning(state, temperament)?;
    let found = melo_sound::note_frequency(nPer, nGen, &tuning, &temperament.ji_map)
        .map_err(ApiError::from)?;
    Ok(NoteFrequencyDto {
        frequency_hz: found.frequency_hz,
        tempered_cents: found.tempered_cents,
        just_intonation_cents: found.just_intonation_cents,
        just_intonation_weight: found.just_intonation_weight,
        tuned_cents: found.tuned_cents,
    })
}

/// A lattice position outside the note-class range is refused.
#[allow(non_snake_case)]
fn lattice_note(nPer: i32, nGen: i32) -> Result<(), ApiError> {
    crate::Note::from_lattice(nPer, nGen)
        .map(|_| ())
        .map_err(|error| ApiError::from(melo_staff::MeloStaffError::OutOfScope { nGen: error.nGen }))
}

/// The Reference Pitch, in hertz, after it moves by the lattice interval of
/// `delta_nPer` periods and `delta_nGen` generators under `state`: the stated
/// Reference Pitch times the size of that interval in the stated tuning. A
/// result outside the Reference Pitches a MeloPresto Sound accepts is refused
/// with `sound.value.out_of_range` (or `sound.value.not_finite`). For every
/// interval, the result equals what
/// [`crate::ModalEngine::transpose_reference_by_lattice_interval`] moves a
/// component prepared with `state` to, and the two refuse the same intervals
/// (`KERN-019`).
#[allow(non_snake_case)]
pub fn transposed_reference_pitch(
    delta_nPer: i32,
    delta_nGen: i32,
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
) -> Result<f64, ApiError> {
    let tuning = stated_tuning(state, temperament)?;
    melo_sound::transposed_reference_tone(delta_nPer, delta_nGen, &tuning)
        .map(f64::from)
        .map_err(ApiError::from)
}

/// How many cents the Blue Axis bends the note-class `nGen` when the axis
/// stands at `blue_axis` (-1 to +1; 0 is the middle). Only the Blue Notes
/// bend; every other note-class, and every note-class at the middle of the
/// axis, gives 0. A position that is not finite or lies outside -1 to +1 is
/// refused as [`crate::ModalEngine::set_blue_axis`] refuses it, and a number
/// that is not a note-class (outside -17 to +17) is refused. For every
/// note-class the result equals [`crate::ModalEngine::blue_axis_delta_cents`]
/// of a component whose Blue Axis stands at `blue_axis` (`KERN-019`); for a
/// number outside the note-class range that method gives 0 where this
/// function refuses.
#[allow(non_snake_case)]
pub fn blue_axis_bend_cents(nGen: i32, blue_axis: f32) -> Result<f64, ApiError> {
    lattice_note(0, nGen)?;
    melo_sound::blue_axis_bend_cents(nGen, blue_axis).map_err(ApiError::from)
}

/// The record of a note starting at lattice position `(nPer, nGen)` under
/// `state`, with strength `strength` and expression `expression`: its place
/// on the lattice, its sounding pitch (its pitch, bent by the Blue Axis
/// position in `expression`), its strength and its expression, numbered
/// `sequence`, for the voice `voice_token`. The record carries the stated
/// state's revision, so a caller states a new state, with a new revision, at
/// every change of tuning. It is refused if any part is out of range: a
/// strength outside 0 to 1, a voice token of zero, an expression control
/// outside its range, a position outside the note-class range (-17 to +17),
/// a position the 2032 note table does not hold, a pitch that is not
/// positive, or a state [`note_frequency`] refuses. It starts nothing. For
/// every position in the note-class range, the record equals the reply of
/// [`crate::ModalEngine::realtime_note_on_2032`] for the same note on a
/// component prepared with `state` and given the state's revision, and the
/// two refuse the same strengths and voice tokens (`KERN-019`). The 2032
/// table also holds 32 notes of nGen -18, which the component starts and
/// this function refuses, because -18 is not a note-class.
#[allow(non_snake_case, clippy::too_many_arguments)]
pub fn note_start_event(
    nPer: i32,
    nGen: i32,
    strength: f32,
    expression: &ExpressionSnapshotDto,
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
    sequence: u64,
    voice_token: u64,
) -> Result<ExportEventDto, ApiError> {
    let voice_id = crate::note_start_voice(voice_token, strength)?;
    let expression = melo_realtime_export::ExpressionSnapshot::new(
        expression.arousal,
        expression.blue_axis,
        expression.motion_vibrato_intensity,
        expression.tremolo_intensity,
    )
    .map_err(crate::export_domain_error)?;
    lattice_note(nPer, nGen)?;
    let tuning = stated_tuning(state, temperament)?;
    let frequency_hz = melo_sound::sounding_frequency(
        nPer,
        nGen,
        &tuning,
        &temperament.ji_map,
        expression.blue_axis(),
    )
    .map_err(ApiError::from)?;
    crate::note_start_record(
        sequence,
        voice_id,
        crate::ExportLatticePoint::new(nPer, nGen),
        frequency_hz,
        strength,
        expression,
        state.revision,
    )
}

/// The five settings of a MeloPresto Sound that set how loud each partial is
/// and how long it rings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartialShapingDto {
    pub pluck_position: f32,
    pub pluck_size: f32,
    pub brightness: f32,
    pub material: f32,
    pub decay: f32,
}

/// One partial of a note under a stated state.
#[allow(non_snake_case)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NotePartialDto {
    /// The partial's number in the harmonic series (1 is the fundamental).
    pub partial: u32,
    /// The partial's lattice position relative to the note, from the temperament.
    pub nPer: i32,
    pub nGen: i32,
    pub frequency_hz: f32,
    /// The resonator-mode gain and decay rate the sound's settings give this
    /// partial. Absent when no settings were stated.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub gain: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub decay_rate_hz: Option<f32>,
}

/// Working storage for [`note_partials`]. A caller makes it once and passes
/// it to every call; the reply of each call lives in it until the next call.
pub struct NotePartialsStorage {
    scratch: dt_tuning::StringModeScratch,
    placed: Vec<melo_sound::NotePartial>,
    partials: Vec<NotePartialDto>,
}

impl NotePartialsStorage {
    pub fn new() -> Self {
        let every_partial = dt_tuning::PARTIALS_2032.len();
        Self {
            scratch: dt_tuning::StringModeScratch::with_capacity(every_partial),
            placed: Vec::with_capacity(every_partial),
            partials: Vec::with_capacity(every_partial),
        }
    }
}

impl Default for NotePartialsStorage {
    fn default() -> Self {
        Self::new()
    }
}

/// The partials a note with fundamental `fundamental_hz` would have under
/// `state`, written into `storage` and returned from it. With a sound's
/// `shaping` settings each partial also carries its gain and decay rate;
/// without them, its position and frequency only. Arousal is not applied
/// (`KERN-010`), and no partial is dropped for a sample rate.
///
/// A successful call asks for no memory, so display code and a component that
/// renders audio call the same function.
pub fn note_partials<'a>(
    fundamental_hz: f32,
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
    shaping: Option<&PartialShapingDto>,
    storage: &'a mut NotePartialsStorage,
) -> Result<&'a [NotePartialDto], ApiError> {
    if !fundamental_hz.is_finite() || fundamental_hz <= 0.0 {
        return Err(api_error!(TuningStatedStateFundamentalNotPositive, "fundamental must be finite and positive";
            value: fundamental_hz));
    }
    let tuning = stated_tuning(state, temperament)?;
    let shaping = shaping.map(|stated| melo_sound::PartialShaping {
        pluck_position: stated.pluck_position,
        pluck_size: stated.pluck_size,
        brightness: stated.brightness,
        material: stated.material,
        decay: stated.decay,
    });
    melo_sound::note_partials(
        fundamental_hz,
        &tuning,
        &temperament.temperament,
        shaping.as_ref(),
        &mut storage.scratch,
        &mut storage.placed,
    );
    storage.partials.clear();
    storage
        .partials
        .extend(storage.placed.iter().map(|partial| NotePartialDto {
            partial: partial.partial as u32,
            nPer: partial.n_per,
            nGen: partial.n_gen,
            frequency_hz: partial.frequency_hz,
            gain: partial.gain,
            decay_rate_hz: partial.decay_rate_hz,
        }));
    Ok(&storage.partials)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DtTuningDto, ModalEngine};
    /// The three lists as the sound-library text the Kernel reads.
    fn library_text(temperaments: &[&str], bodies: &[&str], sounds: &[&str]) -> String {
        let sounds = sounds
            .iter()
            .enumerate()
            .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
            .collect::<Vec<_>>();
        serde_json::json!({"temperaments": temperaments, "bodies": bodies, "sounds": sounds}).to_string()
    }


    fn library(file: &str) -> String {
        format!("{}/../../../../Sounds/library/{file}", env!("CARGO_MANIFEST_DIR"))
    }

    /// Reads the library directory (file-name order, `.json` / `.melosound` only) and builds the engine from the text.
    fn load_library(lib_dir: impl AsRef<std::path::Path>) -> ModalEngine {
        let dir = lib_dir.as_ref();
        let texts = |sub: &str, ext: &str| -> Vec<String> {
            let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
                .expect("read library subdirectory")
                .map(|entry| entry.expect("dir entry").path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
                .collect();
            paths.sort();
            paths
                .iter()
                .map(|p| std::fs::read_to_string(p).expect("read library file"))
                .collect()
        };
        let (temperaments, bodies, sounds) = (
            texts("temperaments", "json"),
            texts("bodies", "json"),
            texts("sounds", "melosound"),
        );
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &refs(&sounds)))
            .expect("library loads")
    }

    fn temperament(name: &str) -> (String, TemperamentData) {
        let text =
            std::fs::read_to_string(library(&format!("temperaments/{name}.temperament.json")))
                .expect("temperament file");
        let data = TemperamentData::from_json(&text).expect("temperament data");
        (text, data)
    }

    fn state(generator_cents: f64, x: f32, y: f32) -> DtSnapshotDto {
        crate::syntonic_realtime_snapshot(
            DtTuningDto {
                period_cents: 1200.0,
                generator_cents,
                reference_tone_hz: 293.6647679174076,
                tone_diamond_x: x,
                tone_diamond_y: y,
            },
            1,
            11,
        )
        .expect("state")
    }

    #[test]
    fn the_stated_frequency_is_the_pitch_sound_production_states() {
        // One calculation (`KERN-019`): the stated pitch is the `f0_hz` of the
        // note-on reply and the component's own `note_frequency`, with the
        // component's Blue Axis anywhere. A Blue Axis bend is a transitory
        // effect and is not part of a note's pitch.
        let (_, syntonic) = temperament("syntonic");
        let mut bent = 0;
        for (generator_cents, x, y, blue_axis) in
            [(700.0, 100.0, 0.0, 0.0), (696.578, 50.0, 60.0, 1.0), (702.0, 60.0, -80.0, -0.6)]
        {
            let stated = state(generator_cents, x, y);
            let mut engine = load_library(library(""));
            let prepared =
                crate::prepare_modal_realtime_snapshot(&mut engine, stated.clone())
                    .expect("prepared");
            engine.set_blue_axis(blue_axis).expect("Blue Axis");
            for note in 30u16..90 {
                let at = crate::dtf0_jk_pair(note).expect("note position");
                let sounded = engine.note_on_2032_auto(note, 0.8).expect("note on");
                engine.all_off();
                let own = engine.note_frequency(i32::from(at.j), i32::from(at.k)).expect("own pitch");
                if engine.blue_axis_delta_cents(at.k as i8) != 0.0 {
                    bent += 1;
                }
                for state in [&stated, &prepared] {
                    let asked =
                        note_frequency(i32::from(at.j), i32::from(at.k), state, &syntonic)
                            .expect("stated frequency");
                    assert_eq!(asked.frequency_hz.to_bits(), sounded.f0_hz.to_bits(), "note {note}");
                    assert_eq!(asked.frequency_hz.to_bits(), own.to_bits(), "note {note}");
                    assert_eq!(asked.tuned_cents, sounded.cents_total);
                }
            }
        }
        assert!(bent > 0, "the grid bends some voices");
    }

    #[test]
    fn a_note_outside_the_lattice_is_refused() {
        let (_, syntonic) = temperament("syntonic");
        assert!(note_frequency(0, 99, &state(700.0, 100.0, 0.0), &syntonic).is_err());
    }

    #[test]
    fn a_state_of_another_temperament_is_refused() {
        let (_, hanson) = temperament("hanson");
        let stated = state(700.0, 100.0, 0.0);
        assert!(note_frequency(0, 0, &stated, &hanson).is_err());
        assert!(note_partials(220.0, &stated, &hanson, None, &mut NotePartialsStorage::new()).is_err());
    }

    #[test]
    fn a_state_with_numbers_out_of_range_is_refused() {
        let (_, syntonic) = temperament("syntonic");
        let mut storage = NotePartialsStorage::new();
        let mut not_a_number = state(700.0, 100.0, 0.0);
        not_a_number.tuning.generator_cents = f64::NAN;
        let mut outside_the_diamond = state(700.0, 100.0, 0.0);
        outside_the_diamond.tuning.tone_diamond_y = 80.0;
        let mut no_such_limit = state(700.0, 100.0, 0.0);
        no_such_limit.definition.prime_limit = 13;
        for refused in [&not_a_number, &outside_the_diamond, &no_such_limit] {
            assert!(note_frequency(0, 0, refused, &syntonic).is_err());
            assert!(note_partials(220.0, refused, &syntonic, None, &mut storage).is_err());
        }
    }

    #[test]
    fn partials_sit_where_the_tuning_puts_them() {
        let (_, syntonic) = temperament("syntonic");
        // Tone Diamond at its right vertex: every partial sits at its tempered position.
        let stated = state(696.578, 100.0, 0.0);
        let mut storage = NotePartialsStorage::new();
        let placed = note_partials(220.0, &stated, &syntonic, None, &mut storage)
            .unwrap()
            .to_vec();
        let partial = |number: u32| placed.iter().find(|p| p.partial == number).unwrap();
        assert_eq!(partial(1).frequency_hz, 220.0);
        assert_eq!((partial(2).nPer, partial(2).nGen), (1, 0));
        assert!((partial(2).frequency_hz - 440.0).abs() < 1e-3);
        // The third partial is a period and a generator above the note.
        assert_eq!((partial(3).nPer, partial(3).nGen), (1, 1));
        let tempered = 220.0 * 2f32.powf((1200.0 + 696.578) / 1200.0);
        assert!((partial(3).frequency_hz - tempered).abs() < 1e-2);
        assert!(placed.iter().all(|p| p.gain.is_none() && p.decay_rate_hz.is_none()));

        // Tone Diamond at its left vertex: every partial is a plain harmonic.
        let harmonic =
            note_partials(220.0, &state(696.578, 0.0, 0.0), &syntonic, None, &mut storage).unwrap();
        for p in harmonic {
            assert!((p.frequency_hz - 220.0 * p.partial as f32).abs() < 0.05 * p.partial as f32);
        }

        // A sound's settings add loudness and ring time and move nothing.
        let shaping = PartialShapingDto {
            pluck_position: 80.0,
            pluck_size: 60.0,
            brightness: 40.0,
            material: 50.0,
            decay: 100.0,
        };
        let shaped = note_partials(220.0, &stated, &syntonic, Some(&shaping), &mut storage)
            .unwrap()
            .to_vec();
        assert_eq!(shaped.len(), placed.len());
        for (with, without) in shaped.iter().zip(&placed) {
            assert_eq!(with.frequency_hz, without.frequency_hz);
            assert!(with.gain.unwrap() > 0.0 && with.decay_rate_hz.unwrap() > 0.0);
        }
        assert!(note_partials(0.0, &stated, &syntonic, None, &mut storage).is_err());
    }

    /// The states of the parity grids: three periods and generators, Tone
    /// Diamond points across the diamond, Reference Pitches near both limits,
    /// and every prime limit the Kernel accepts.
    fn grid_states() -> Vec<DtSnapshotDto> {
        let mut states = Vec::new();
        for (period_cents, generator_cents, x, y) in
            [(1200.0, 700.0, 100.0, 0.0), (1198.0, 696.578, 50.0, 60.0), (1203.5, 702.0, 60.0, -80.0)]
        {
            for reference_tone_hz in [293.6647679174076, 21.0, 3900.0] {
                for prime_limit in [5, 7, 11] {
                    let mut stated = state(generator_cents, x, y);
                    stated.tuning.period_cents = period_cents;
                    stated.tuning.reference_tone_hz = reference_tone_hz;
                    states.push(
                        crate::syntonic_realtime_snapshot(stated.tuning.clone(), 1, prime_limit)
                            .expect("state"),
                    );
                }
            }
        }
        states
    }

    /// Every note of the 2032 table whose note-class is in the note-class range.
    fn notes_in_range() -> impl Iterator<Item = (u16, i32, i32)> {
        (0u16..)
            .map_while(|note| crate::dtf0_jk_pair(note).map(|at| (note, i32::from(at.j), i32::from(at.k))))
            .filter(|&(_, _, nGen)| (crate::MIN_NGEN..=crate::MAX_NGEN).contains(&nGen))
    }

    /// The records of the notes `notes` started on `engine` and stated under
    /// `stated`, compared field for field. Returns how many records each Blue
    /// Note gave with a bend (Me, Te, Fi) and how many records in all.
    #[allow(non_snake_case)]
    fn compare_note_starts(
        engine: &mut ModalEngine,
        stated: &DtSnapshotDto,
        temperament: &TemperamentData,
        notes: &[(u16, i32, i32)],
        strengths: &[f32],
        voice_tokens: &[u64],
    ) -> ([usize; 3], usize) {
        let expression = engine.realtime_expression_snapshot().expect("expression");
        let (mut bent, mut records) = ([0; 3], 0);
        for &(note, nPer, nGen) in notes {
            for &strength in strengths {
                for &voice_token in voice_tokens {
                    let sequence = 40 + u64::from(note);
                    let sounded =
                        engine.realtime_note_on_2032(note, strength, sequence, voice_token, stated.revision);
                    engine.all_off();
                    let asked = note_start_event(
                        nPer, nGen, strength, &expression, stated, temperament, sequence, voice_token,
                    );
                    same_reply(&asked, &sounded, &format!("note {note} at {strength}, token {voice_token}"));
                    let Ok(record) = asked else { continue };
                    records += 1;
                    let pitch = note_frequency(nPer, nGen, stated, temperament).unwrap().frequency_hz;
                    if record.sounding_pitch.unwrap().frequency_hz != pitch {
                        let blue_note = [-5, -4, 4].iter().position(|&blue| blue == nGen);
                        bent[blue_note.expect("only a Blue Note bends")] += 1;
                    }
                }
            }
        }
        (bent, records)
    }

    fn same_reply<T: PartialEq + std::fmt::Debug>(
        asked: &Result<T, ApiError>,
        sounded: &Result<T, ApiError>,
        what: &str,
    ) {
        match (asked, sounded) {
            (Ok(asked), Ok(sounded)) => assert_eq!(asked, sounded, "{what}"),
            (Err(asked), Err(sounded)) => assert_eq!(asked.code(), sounded.code(), "{what}"),
            _ => panic!("{what}: stated {asked:?}, sound production {sounded:?}"),
        }
    }

    #[test]
    fn the_stated_reference_pitch_is_the_one_sound_production_moves_to() {
        // One calculation (`KERN-019`): the Reference Pitch after a lattice
        // interval under a stated state is the one the sound-production
        // component moves to, bit for bit, and both refuse the same intervals.
        let (_, syntonic) = temperament("syntonic");
        let mut engine = load_library(library(""));
        let (mut moved, mut refused) = (0, 0);
        for stated in grid_states() {
            let prepared =
                crate::prepare_modal_realtime_snapshot(&mut engine, stated.clone()).expect("prepared");
            let before = engine.tuning_reference_tone().expect("reference");
            let intervals = (-5..=5)
                .flat_map(|n_per| (-14..=14).map(move |n_gen| (n_per, n_gen)))
                .chain([(i32::MAX, 0), (i32::MIN, 0), (0, i32::MAX), (0, i32::MIN)]);
            for (delta_nPer, delta_nGen) in intervals {
                let sounded = engine
                    .transpose_reference_by_lattice_interval(delta_nPer, delta_nGen)
                    .map(f64::from);
                engine.set_tuning_reference_tone(before).expect("reset");
                for state in [&stated, &prepared] {
                    let asked = transposed_reference_pitch(delta_nPer, delta_nGen, state, &syntonic);
                    let what = format!("{delta_nPer}, {delta_nGen} from {}", state.tuning.reference_tone_hz);
                    same_reply(&asked, &sounded, &what);
                    match asked {
                        Ok(hz) => {
                            moved += 1;
                            assert_eq!(hz.to_bits(), sounded.as_ref().unwrap().to_bits(), "{what}");
                        }
                        Err(_) => refused += 1,
                    }
                }
            }
        }
        assert!(moved > 0 && refused > 0, "the grid moves and refuses");
        // The arithmetic: periods and generators in the stated tuning.
        let stated = state(696.578, 100.0, 0.0);
        let fifth = transposed_reference_pitch(0, 1, &stated, &syntonic).unwrap();
        let expected = 293.6647679174076_f32 * 2f32.powf(696.578_f32 / 1200.0);
        assert_eq!(fifth, f64::from(expected));
        assert_eq!(transposed_reference_pitch(0, 0, &stated, &syntonic).unwrap(), f64::from(293.6647679174076_f32));
    }

    #[test]
    fn the_stated_reference_pitch_refuses_what_note_frequency_refuses() {
        let (_, syntonic) = temperament("syntonic");
        let (_, hanson) = temperament("hanson");
        let mut not_a_number = state(700.0, 100.0, 0.0);
        not_a_number.tuning.generator_cents = f64::NAN;
        let mut no_such_limit = state(700.0, 100.0, 0.0);
        no_such_limit.definition.prime_limit = 13;
        for refused in [&not_a_number, &no_such_limit] {
            assert!(transposed_reference_pitch(0, 1, refused, &syntonic).is_err());
        }
        assert_eq!(
            transposed_reference_pitch(0, 1, &state(700.0, 100.0, 0.0), &hanson).unwrap_err().code(),
            crate::ApiErrorCode::TuningStatedStateTemperamentMismatch
        );
        // Past either limit of the Reference Pitch.
        let stated = state(700.0, 100.0, 0.0);
        assert!(transposed_reference_pitch(4, 0, &stated, &syntonic).is_err());
        assert!(transposed_reference_pitch(-4, 0, &stated, &syntonic).is_err());
    }

    /// Blue Axis positions of the parity grid: both limits, every landing,
    /// points between them, and the nearest numbers inside the limits.
    const BLUE_AXIS_POSITIONS: [f32; 16] = [
        -1.0, -0.999_999_94, -0.8, -0.474, -0.3, -0.000_001, 0.0, 0.000_001, 0.1, 0.153, 0.3,
        0.445, 0.7, 0.999_999_94, 1.0, -0.0,
    ];

    #[test]
    fn the_stated_blue_axis_bend_is_the_one_sound_production_applies() {
        // One calculation (`KERN-019`): the bend at a stated Blue Axis position
        // is the one the sound-production component applies at that position,
        // bit for bit, for every note-class.
        let mut engine = load_library(library(""));
        let mut bent = 0;
        for blue_axis in BLUE_AXIS_POSITIONS {
            engine.set_blue_axis(blue_axis).expect("Blue Axis");
            for nGen in -17..=17 {
                let asked = blue_axis_bend_cents(nGen, blue_axis).expect("bend");
                let sounded = engine.blue_axis_delta_cents(nGen as i8);
                assert_eq!(asked.to_bits(), sounded.to_bits(), "nGen {nGen} at {blue_axis}");
                if asked != 0.0 {
                    bent += 1;
                    assert!(melo_sound::blues_blue_axis_is_blue_class(nGen as i16));
                }
            }
        }
        assert!(bent > 0, "the grid bends the Blue Notes");
        assert_eq!(blue_axis_bend_cents(-5, 0.0).unwrap().to_bits(), 0.0_f64.to_bits());
        // Refusals: positions the sound-production component refuses too, and
        // numbers that are not note-classes.
        for refused in [1.000_000_1, -1.000_000_1, 2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let asked = blue_axis_bend_cents(-5, refused).unwrap_err();
            let sounded = engine.set_blue_axis(refused).unwrap_err();
            assert_eq!(asked.code(), sounded.code(), "{refused}");
        }
        for not_a_note_class in [18, -18, i32::MAX, i32::MIN] {
            assert!(blue_axis_bend_cents(not_a_note_class, 0.5).is_err());
        }
    }

    #[test]
    fn the_stated_note_start_is_the_record_sound_production_writes() {
        // One calculation (`KERN-019`): the record of a note starting under a
        // stated state is the record the sound-production component writes
        // when it starts that note in that state, field for field, for every
        // note of the 2032 table in the note-class range, and both refuse the
        // same strengths and voice tokens.
        let (_, syntonic) = temperament("syntonic");
        let notes: Vec<_> = notes_in_range().collect();
        let refusal_notes: Vec<_> = notes.iter().copied().step_by(97).collect();
        let (mut bent, mut records) = ([0; 3], 0);
        for stated in grid_states() {
            // A component holds released voices until they ring out, so each
            // state is prepared on a fresh one.
            let mut engine = load_library(library(""));
            crate::prepare_modal_realtime_snapshot(&mut engine, stated.clone()).expect("prepared");
            for blue_axis in [-1.0, -0.474, 0.0, 0.6, 1.0] {
                engine.set_blue_axis(blue_axis).expect("Blue Axis");
                let (each, all) = compare_note_starts(&mut engine, &stated, &syntonic, &notes, &[0.8], &[7]);
                (0..3).for_each(|blue_note| bent[blue_note] += each[blue_note]);
                records += all;
                compare_note_starts(
                    &mut engine, &stated, &syntonic, &refusal_notes,
                    &[0.0, 1.0, 1.000_001, -0.1, f32::NAN], &[7, 0],
                );
            }
        }
        assert!(records > 0);
        assert!(bent.iter().all(|&count| count > 0), "Me, Te and Fi bent: {bent:?}");
    }

    #[test]
    fn a_record_carries_the_revision_of_the_state_made_after_each_tuning_change() {
        // A caller holds a stated state and makes a new one, with a new
        // revision, at each change of tuning. The component is retuned in the
        // same way, and the records agree after each change.
        let (_, syntonic) = temperament("syntonic");
        let notes: Vec<_> = notes_in_range().step_by(5).collect();
        let mut engine = load_library(library(""));
        let mut stated = crate::prepare_modal_realtime_snapshot(&mut engine, state(696.578, 50.0, 60.0))
            .expect("prepared");
        engine.set_blue_axis(-0.474).expect("Blue Axis");
        let retunings: [&dyn Fn(&mut ModalEngine); 4] = [
            &|engine| { engine.transpose_reference_by_lattice_interval(0, 3).expect("key change"); },
            &|engine| engine.set_tuning_generator_cents(701.0).expect("generator"),
            &|engine| engine.set_tone_diamond(30.0, -20.0).expect("Tone Diamond"),
            &|engine| { engine.transpose_reference_by_lattice_interval(-1, -2).expect("key change"); },
        ];
        let (mut bent, mut records) = compare_note_starts(&mut engine, &stated, &syntonic, &notes, &[0.6], &[3]);
        for retune in retunings {
            retune(&mut engine);
            let tuning = engine.realtime_tuning_snapshot().expect("tuning");
            stated = crate::captured_realtime_snapshot(
                stated.clone(), tuning, stated.revision + 1, stated.effective_sequence + 1,
            )
            .expect("new state");
            let (each, all) = compare_note_starts(&mut engine, &stated, &syntonic, &notes, &[0.6], &[3]);
            (0..3).for_each(|blue_note| bent[blue_note] += each[blue_note]);
            records += all;
            let record = note_start_event(
                0, 0, 0.6, &engine.realtime_expression_snapshot().unwrap(), &stated, &syntonic, 1, 3,
            )
            .unwrap();
            assert_eq!(record.snapshot_revision, stated.revision);
        }
        assert_eq!(stated.revision, 5);
        assert!(records > 0 && bent.iter().all(|&count| count > 0), "{bent:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn notes_of_the_table_outside_the_note_class_range_are_refused_but_sounded() {
        // The 2032 table holds 32 notes of nGen -18, which the component
        // starts and the stated functions refuse, because -18 is not a
        // note-class. The table holds no note of nGen +18.
        let (_, syntonic) = temperament("syntonic");
        let stated = state(696.578, 100.0, 0.0);
        let mut engine = load_library(library(""));
        crate::prepare_modal_realtime_snapshot(&mut engine, stated.clone()).expect("prepared");
        engine.set_blue_axis(0.6).expect("Blue Axis");
        let expression = engine.realtime_expression_snapshot().unwrap();
        let outside: Vec<_> = (0u16..)
            .map_while(|note| crate::dtf0_jk_pair(note).map(|at| (note, i32::from(at.j), i32::from(at.k))))
            .filter(|&(_, _, nGen)| !(crate::MIN_NGEN..=crate::MAX_NGEN).contains(&nGen))
            .collect();
        assert_eq!(outside.len(), 32);
        assert!(outside.iter().all(|&(_, _, nGen)| nGen == -18));
        assert_eq!(outside[0], (136, 6, -18));
        for (note, nPer, nGen) in outside {
            let sounded = engine.realtime_note_on_2032(note, 0.5, 1, 9, stated.revision).expect("sounded");
            engine.all_off();
            let lattice = sounded.lattice.unwrap();
            assert_eq!((lattice.nPer, lattice.nGen), (nPer, nGen));
            assert!(sounded.sounding_pitch.unwrap().frequency_hz > 0.0);
            let refused = note_start_event(nPer, nGen, 0.5, &expression, &stated, &syntonic, 1, 9).unwrap_err();
            assert_eq!(refused.code(), crate::ApiErrorCode::TheoryNoteClassOutOfScope);
            assert!(note_frequency(nPer, nGen, &stated, &syntonic).is_err());
        }
        for nGen in [-18, 18] {
            assert_eq!(engine.blue_axis_delta_cents(nGen as i8), 0.0);
            assert_eq!(
                blue_axis_bend_cents(nGen, 0.6).unwrap_err().code(),
                crate::ApiErrorCode::TheoryNoteClassOutOfScope
            );
        }
        assert!(crate::dtf0_note_for_period_generator(0, 18).is_none());
        // No name and no label for nGen -18: the catalog ends at -17.
        assert!(crate::canonical_note_class_catalog().iter().all(|&(nGen, _)| nGen >= -17));
        assert!(crate::canonical_note_class_name(-18).is_err());
        for pack in crate::note_label_pack_ids() {
            assert!(crate::note_class_display_label(-18, &pack).is_err(), "{pack}");
            assert!(crate::note_name_display_label(6, -18, &pack).is_err(), "{pack}");
        }
    }

    #[test]
    #[allow(non_snake_case)]
    fn a_note_start_the_table_does_not_hold_is_refused() {
        // Each nGen of the table holds one unbroken run of nPer; a position
        // just past either end of a run, or past the table's nGen, is refused
        // as the component refuses to start it.
        let (_, syntonic) = temperament("syntonic");
        let stated = state(696.578, 100.0, 0.0);
        let expression = ExpressionSnapshotDto {
            arousal: 0.0,
            blue_axis: 0.0,
            motion_vibrato_intensity: 0.0,
            tremolo_intensity: 0.0,
        };
        let start = |nPer, nGen| note_start_event(nPer, nGen, 0.5, &expression, &stated, &syntonic, 1, 9);
        for nGen in [crate::MIN_NGEN, -5, 0, 4, crate::MAX_NGEN] {
            let run: Vec<i32> = notes_in_range().filter(|&(_, _, k)| k == nGen).map(|(_, j, _)| j).collect();
            let (low, high) = (*run.iter().min().unwrap(), *run.iter().max().unwrap());
            assert!(start(low, nGen).is_ok() && start(high, nGen).is_ok(), "nGen {nGen}");
            for past in [low - 1, high + 1, 100, i32::MIN, i32::MAX] {
                let refused = start(past, nGen).unwrap_err();
                assert_eq!(refused.code(), crate::ApiErrorCode::TuningLatticeOutOfRange, "{past}, {nGen}");
            }
        }
    }

    #[test]
    fn the_stated_note_start_sounds_the_bent_pitch_and_refuses_what_is_out_of_range() {
        let (_, syntonic) = temperament("syntonic");
        let stated = state(696.578, 100.0, 0.0);
        let expression = |blue_axis| ExpressionSnapshotDto {
            arousal: 0.0,
            blue_axis,
            motion_vibrato_intensity: 0.0,
            tremolo_intensity: 0.0,
        };
        // Me (nGen -5) at the far left of the Blue Axis sounds bent by the
        // Blue Axis; at the middle it sounds its note's pitch.
        let pitch = note_frequency(1, -5, &stated, &syntonic).unwrap().frequency_hz;
        let rest = note_start_event(1, -5, 0.5, &expression(0.0), &stated, &syntonic, 1, 9).unwrap();
        assert_eq!(rest.sounding_pitch.unwrap().frequency_hz, pitch);
        let bend = blue_axis_bend_cents(-5, -1.0).unwrap();
        let bent = note_start_event(1, -5, 0.5, &expression(-1.0), &stated, &syntonic, 1, 9).unwrap();
        assert_eq!(bent.sounding_pitch.unwrap().frequency_hz, pitch * (bend / 1200.0).exp2());
        assert_eq!(bent.kind, crate::ExportEventKindDto::NoteStart);
        assert_eq!((bent.lattice.unwrap().nPer, bent.lattice.unwrap().nGen), (1, -5));
        assert_eq!((bent.sequence, bent.voice_token, bent.strength), (1, Some(9), Some(0.5)));
        assert_eq!(bent.snapshot_revision, stated.revision);
        assert_eq!(bent.expression, Some(expression(-1.0)));
        // Refusals.
        let start = |nGen, strength, expression: &ExpressionSnapshotDto, token| {
            note_start_event(0, nGen, strength, expression, &stated, &syntonic, 1, token)
        };
        assert!(start(18, 0.5, &expression(0.0), 9).is_err(), "not a note-class");
        assert!(start(0, 1.5, &expression(0.0), 9).is_err(), "strength");
        assert!(start(0, 0.5, &expression(0.0), 0).is_err(), "voice token");
        assert!(start(0, 0.5, &expression(1.5), 9).is_err(), "Blue Axis");
        for out_of_range in [
            ExpressionSnapshotDto { arousal: 2.0, ..expression(0.0) },
            ExpressionSnapshotDto { motion_vibrato_intensity: -1.0, ..expression(0.0) },
            ExpressionSnapshotDto { tremolo_intensity: f32::NAN, ..expression(0.0) },
        ] {
            assert!(start(0, 0.5, &out_of_range, 9).is_err(), "{out_of_range:?}");
        }
        let (_, hanson) = temperament("hanson");
        assert!(note_start_event(0, 0, 0.5, &expression(0.0), &stated, &hanson, 1, 9).is_err());
    }
}
