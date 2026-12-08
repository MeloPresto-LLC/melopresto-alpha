// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The engine's records come from a stated tuning state and the Kernel's
//! stateless functions; the engine holds no sound production. These tests
//! hold every fact it states to the Kernel's sound-production component
//! (`ModalEngine`), which MeloPresto Synth is built on and which only this
//! crate's tests may name. `ComponentSource` below is the oracle: the
//! engine's code as it stood when it asked the component for every fact.
//! It runs side by side with the engine, and the tests require the same
//! records, the same bytes for a MIDI port, the same words for a hosted
//! synthesizer and the same refusals. The oracle renders (its voices ring
//! out as the plug-in's do); the engine renders nothing, and the tests
//! require its stream to be silent wherever no hosted synthesizer plays.

use super::*;
use crate::sound_library::{test_library, test_library_text};
use crate::stated_tuning::{note_end_event, tuning_event, StatedTuning, DEFAULT_SOUND_NAME, MELOPRESTO_SYNTH_VOICES};

/// The Kernel's sound-production component over the library the app ships,
/// as MeloPresto Synth builds it. Tests only.
fn component() -> melo_api::ModalEngine {
    melo_api::ModalEngine::from_library_text(test_library_text()).expect("the component reads the library")
}

/// The engine as it stood when the component gave it every fact: every note
/// record, every tuning, every key change and every voice taken was the
/// component's. Only the parts that state facts are kept; the hosted
/// synthesizer's sound and the debug bridge are left out.
struct ComponentSource {
    engine: melo_api::ModalEngine,
    tuning_presets: Vec<melo_api::DtTuning>,
    performance_sequence: u64,
    performance_voices: [Option<(u16, u64)>; 64],
    motion: MotionExpressionTracker,
    motion_controls: MotionExpressionControls,
    left: [f32; BLOCK_SIZE],
    right: [f32; BLOCK_SIZE],
}

impl ComponentSource {
    fn new(snapshot: Option<&melo_api::DtSnapshotDto>, tunings: &[melo_api::DtTuningDto]) -> Self {
        Self::new_at(DEFAULT_SAMPLE_RATE, snapshot, tunings)
    }

    fn new_at(sample_rate: f32, snapshot: Option<&melo_api::DtSnapshotDto>, tunings: &[melo_api::DtTuningDto]) -> Self {
        let mut engine = component();
        engine.set_instrument(DEFAULT_SOUND_NAME).unwrap();
        let _ = engine.set_sample_rate(sample_rate);
        let mut source = Self {
            engine,
            tuning_presets: Vec::new(),
            performance_sequence: 0,
            performance_voices: [None; 64],
            motion: MotionExpressionTracker::new(),
            motion_controls: MotionExpressionControls::neutral(),
            left: [0.0; BLOCK_SIZE],
            right: [0.0; BLOCK_SIZE],
        };
        if let Some(snapshot) = snapshot {
            melo_api::prepare_modal_realtime_snapshot(&mut source.engine, snapshot.clone()).unwrap();
            source.performance_sequence = snapshot.effective_sequence.saturating_sub(1);
        }
        if !tunings.is_empty() {
            let initial = snapshot.unwrap();
            let restore = melo_api::DtTuning::try_from(source.engine.realtime_tuning_snapshot().unwrap()).unwrap();
            for &tuning in tunings {
                let mut requested = initial.clone();
                requested.tuning = tuning;
                let requested = melo_api::validate_realtime_snapshot(requested).unwrap();
                let prepared = melo_api::DtTuning::try_from(tuning).unwrap();
                source.engine.apply_prepared_numeric_tuning(&prepared).unwrap();
                let mut actual = requested.clone();
                actual.tuning = source.engine.realtime_tuning_snapshot().unwrap();
                melo_api::verify_prepared_realtime_snapshot(&requested, &actual).unwrap();
                source.tuning_presets.push(prepared);
            }
            source.engine.apply_prepared_numeric_tuning(&restore).unwrap();
        }
        source
    }

    /// The stated state a MeloPresto Support receiver was given for a
    /// component never prepared: the component's own tuning and prime limit.
    fn unprepared_state(&self) -> melo_api::DtSnapshotDto {
        let prime_limit = match self.engine.prime_limit().unwrap() as i32 {
            0 => 5,
            1 => 7,
            2 => 11,
            code => panic!("the component states prime-limit code {code}, which names no prime limit"),
        };
        melo_api::syntonic_realtime_snapshot(self.engine.realtime_tuning_snapshot().unwrap(), 1, prime_limit).unwrap()
    }

    /// The former debug bridge's whole-tuning setting: the component alone.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_tuning_snapshot(&mut self, snapshot: TuningSnapshot) -> bool {
        self.engine
            .set_tuning_snapshot(
                TEMPERAMENT_NAMES[snapshot.temperament_idx as usize],
                snapshot.generator_cents,
                snapshot.period_cents,
                snapshot.reference_tone,
                snapshot.prime_limit,
                snapshot.tone_diamond_x,
                snapshot.tone_diamond_y,
            )
            .is_ok()
    }

    /// The former debug bridge's single-parameter setting: the component
    /// alone, a Tone Diamond coordinate set with the component's other one.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_param(&mut self, id: &str, value: f32) -> bool {
        match id {
            "tuning.tone_diamond.x" => self.engine.tone_diamond_y().and_then(|y| self.engine.set_tone_diamond(value, y)).is_ok(),
            "tuning.tone_diamond.y" => self.engine.tone_diamond_x().and_then(|x| self.engine.set_tone_diamond(x, value)).is_ok(),
            id => self.engine.set_param_f32(id, value).is_ok(),
        }
    }

    fn render_frames(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]) {
        if control.hosted_wants_tuning.swap(false, Ordering::AcqRel) {
            let event = melo_api::ExportEventDto { sequence: 0, kind: melo_api::ExportEventKindDto::Snapshot, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: control.performance_revision.load(Ordering::Acquire) };
            let stated = self.engine.realtime_tuning_snapshot().is_ok_and(|tuning| control.hosted_events.push_tuning(event, 0, Some(tuning)));
            if !stated {
                control.hosted_wants_tuning.store(true, Ordering::Release);
            }
        }
        if control.take_all_off() {
            self.all_off(control);
        } else {
            self.drain_commands(control);
        }
        if control.take_all_off() {
            self.all_off(control);
        }
        let gestures = self.motion.extract(control.latest_motion_sample(), control.shift_active());
        self.apply_motion_controls(control, MotionExpressionRouter::route(gestures, MotionAxisSwitches::all_active()));
        let state = crate::continuous_state::ContinuousState {
            revision: 0,
            effective_sequence: self.performance_sequence,
            tuning: self.engine.realtime_tuning_snapshot().unwrap(),
            expression: self.engine.realtime_expression_snapshot().unwrap(),
            voices: self.performance_voices.map(|held| {
                let (note, voice) = held?;
                let at = melo_api::dtf0_jk_pair(note)?;
                let unbent = self.engine.note_frequency(i32::from(at.j), i32::from(at.k)).ok()?;
                let bend = self.engine.blue_axis_delta_cents(at.k as i8);
                Some(crate::continuous_state::VoicePitch { voice, frequency_hz: unbent * 2.0_f64.powf(bend / 1200.0) })
            }),
        };
        control.continuous.publish(&state, control.performance_revision.load(Ordering::Acquire));
        if control.hosted_accepts_continuous.load(Ordering::Acquire) { control.hosted_continuous_changed.store(true, Ordering::Release); }

        let mut offset = 0;
        while offset < output.len() {
            let chunk = (output.len() - offset).min(BLOCK_SIZE);
            self.left[..chunk].fill(0.0);
            self.right[..chunk].fill(0.0);
            self.engine.render_stereo(&mut self.left[..chunk], &mut self.right[..chunk]);
            for (frame_index, frame) in output[offset..offset + chunk].iter_mut().enumerate() {
                *frame = (self.left[frame_index], self.right[frame_index]);
            }
            offset += chunk;
        }
    }

    fn all_off(&mut self, control: &AudioSharedControl) {
        self.engine.all_off();
        self.performance_voices.fill(None);
        control.performance.overflow.store(true, Ordering::Release);
        self.performance_sequence += 1;
        control.performance_tuning.hold_sequence(self.performance_sequence);
        control.record_all_off_for_outputs(self.performance_sequence, control.performance_revision.load(Ordering::Acquire));
        control.queue.drain_discard();
        self.motion.reset_expression();
        self.apply_motion_controls(control, MotionExpressionControls::neutral());
    }

    fn apply_motion_controls(&mut self, control: &AudioSharedControl, controls: MotionExpressionControls) {
        control.publish_motion(controls);
        if controls.close_to(self.motion_controls) {
            return;
        }
        let _ = self.engine.set_arousal(controls.arousal);
        let _ = self.engine.set_blue_axis(controls.blue_axis);
        let _ = self.engine.set_motion_vibrato_intensity(controls.motion_vibrato_intensity);
        let _ = self.engine.set_tremolo_intensity(controls.tremolo_intensity);
        self.motion_controls = controls;
    }

    fn drain_commands(&mut self, control: &AudioSharedControl) {
        while let Some((cmd, captured_ns)) = control.queue.pop_timed() {
            match cmd {
                AudioCmd::PerformanceFence => control.performance_fence_ns.store(captured_ns, Ordering::Release),
                AudioCmd::NoteOn2032 { note, vel_u8 } => {
                    if self.performance_voices.iter().flatten().any(|(active, _)| *active == note) {
                        continue;
                    }
                    if let Some(taken) = self.engine.held_note_2032_taken_by_next_note_on() {
                        if let Some(held) = self.performance_voices.iter().position(|v| v.is_some_and(|(active, _)| active == taken)) {
                            let (_, voice) = self.performance_voices[held].take().unwrap();
                            let sequence = self.performance_sequence + 1;
                            if let Ok(event) = self.engine.realtime_note_off_2032(taken, sequence, voice, control.performance_revision.load(Ordering::Acquire)) {
                                self.performance_sequence = sequence;
                                control.record_note_event(event, captured_ns);
                            }
                        }
                    }
                    let Some(slot) = self.performance_voices.iter().position(Option::is_none) else {
                        control.performance.overflow.store(true, Ordering::Release);
                        continue;
                    };
                    let sequence = self.performance_sequence + 1;
                    if let Ok(event) = self.engine.realtime_note_on_2032(note, f32::from(vel_u8) / 255.0, sequence, sequence, control.performance_revision.load(Ordering::Acquire)) {
                        self.performance_sequence = sequence;
                        self.performance_voices[slot] = Some((note, sequence));
                        control.record_note_event(event, captured_ns);
                        let _ = self.motion.accepted_note(control.latest_motion_sample());
                    }
                }
                AudioCmd::NoteOff2032 { note } => {
                    if let Some(slot) = self.performance_voices.iter().position(|v| v.is_some_and(|(active, _)| active == note)) {
                        let (_, voice) = self.performance_voices[slot].take().unwrap();
                        let sequence = self.performance_sequence + 1;
                        if let Ok(event) = self.engine.realtime_note_off_2032(note, sequence, voice, control.performance_revision.load(Ordering::Acquire)) {
                            self.performance_sequence = sequence;
                            control.record_note_event(event, captured_ns);
                        }
                    }
                }
                AudioCmd::ReferenceTranspose { delta_nPer, delta_nGen } => {
                    let accepted = self.engine.transpose_reference_by_lattice_interval(i32::from(delta_nPer), i32::from(delta_nGen));
                    if let Ok(reference_hz) = accepted {
                        control.reference.moved_by(delta_nPer, delta_nGen, reference_hz);
                        if let Ok(tuning) = self.engine.realtime_tuning_snapshot() {
                            let sequence = self.performance_sequence + 1;
                            let revision = control.performance_revision.fetch_add(1, Ordering::AcqRel) + 1;
                            self.performance_sequence = sequence;
                            let event = melo_api::ExportEventDto { sequence, kind: melo_api::ExportEventKindDto::Snapshot, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: revision };
                            control.performance.push_state(event, captured_ns, Some(tuning), None, Some((delta_nPer, delta_nGen)));
                            if control.hosted_active.load(Ordering::Acquire) {
                                control.hosted_events.push_tuning(event, captured_ns, Some(tuning));
                            }
                        } else {
                            control.performance.overflow.store(true, Ordering::Release);
                        }
                    } else {
                        control.performance.overflow.store(true, Ordering::Release);
                    }
                }
                AudioCmd::TuningPreset { index } => {
                    let accepted = self.tuning_presets.get(usize::from(index)).copied().is_some_and(|preset| self.engine.apply_prepared_numeric_tuning(&preset).is_ok());
                    if accepted {
                        match self.engine.tuning_reference_tone() {
                            Ok(reference_hz) => control.reference.prepared_state_selected(index, reference_hz),
                            Err(_) => control.reference.lost_its_name(f32::NAN),
                        }
                        if let Ok(tuning) = self.engine.realtime_tuning_snapshot() {
                            let sequence = self.performance_sequence + 1;
                            let revision = control.performance_revision.fetch_add(1, Ordering::AcqRel) + 1;
                            self.performance_sequence = sequence;
                            let event = melo_api::ExportEventDto { sequence, kind: melo_api::ExportEventKindDto::Snapshot, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: revision };
                            control.performance.push_state(event, captured_ns, Some(tuning), Some(index), None);
                            if control.hosted_active.load(Ordering::Acquire) {
                                control.hosted_events.push_tuning(event, captured_ns, Some(tuning));
                            }
                        } else {
                            control.performance.overflow.store(true, Ordering::Release);
                        }
                    } else {
                        control.performance.overflow.store(true, Ordering::Release);
                    }
                }
            }
        }
    }
}

/// The four stated states the comparisons run under: free play (no stated
/// state given; the default sound's own tuning), and three prepared states,
/// one at each prime limit, the first with a Tone Diamond point away from
/// the corner and a generator that is not a binary32 number.
fn prepared_states() -> Vec<(melo_api::DtSnapshotDto, Vec<melo_api::DtTuningDto>)> {
    let tuning = |generator_cents: f64, reference_tone_hz: f64, tone_diamond_x: f32, tone_diamond_y: f32| melo_api::DtTuningDto {
        period_cents: 1200.0,
        generator_cents,
        reference_tone_hz,
        tone_diamond_x,
        tone_diamond_y,
    };
    vec![
        (
            melo_api::syntonic_realtime_snapshot(tuning(696.578, 293.664_767_917_407_6, 50.0, 40.0), 3, 11).unwrap(),
            vec![tuning(720.0, 329.627_56, 50.0, 40.0), tuning(701.955, 261.625_565, 0.0, 0.0), tuning(696.578, 440.0, 50.0, 40.0)],
        ),
        (
            melo_api::syntonic_realtime_snapshot(tuning(700.0, 293.664_76, 0.0, 0.0), 1, 7).unwrap(),
            vec![tuning(697.0, 300.0, 30.0, -20.0)],
        ),
        (melo_api::syntonic_realtime_snapshot(tuning(703.0, 196.0, 100.0, 0.0), 9, 5).unwrap(), Vec::new()),
    ]
}

fn note(n_per: i32, n_gen: i32) -> u16 {
    melo_api::dtf0_note_for_period_generator(n_per as i16, n_gen as i16).expect("a note of the 2032 table")
}

/// The 2032 table's notes, with their lattice positions.
fn table() -> Vec<(u16, i32, i32)> {
    (0..=u16::MAX)
        .map_while(|number| melo_api::dtf0_jk_pair(number).map(|place| (number, i32::from(place.j), i32::from(place.k))))
        .collect()
}

/// Every note of the 2032 table a note-button can stand for: every position
/// whose generator count is a note-class (-17 to +17).
fn reachable() -> Vec<(u16, i32, i32)> {
    table().into_iter().filter(|(_, _, n_gen)| (-17..=17).contains(n_gen)).collect()
}

#[test]
fn the_table_holds_32_notes_that_are_not_note_classes_and_every_other_is_reachable() {
    let table = table();
    assert_eq!(table.len(), 1152);
    let outside: Vec<_> = table.iter().filter(|(_, _, n_gen)| !(-17..=17).contains(n_gen)).collect();
    assert_eq!(outside.len(), 32);
    assert!(outside.iter().all(|(_, _, n_gen)| *n_gen == -18));
    assert_eq!(reachable().len(), 1120);
}

/// For every reachable note, under each stated state, after key changes and
/// prepared tuning choices, at each Blue Axis position and strength, the
/// record of its start and of its end from the stated state equals the
/// component's, field for field, and the stated tuning equals the tuning
/// the component then sounds.
#[test]
fn every_reachable_note_has_the_components_record_under_every_stated_state() {
    let mut states: Vec<(Option<melo_api::DtSnapshotDto>, Vec<melo_api::DtTuningDto>)> = vec![(None, Vec::new())];
    states.extend(prepared_states().into_iter().map(|(state, tunings)| (Some(state), tunings)));
    let notes = reachable();
    let mut compared = 0usize;
    for (snapshot, tunings) in &states {
        let mut source = ComponentSource::new(snapshot.as_ref(), tunings);
        let mut stated = match snapshot {
            Some(snapshot) => StatedTuning::prepared(test_library(), snapshot, tunings).unwrap(),
            None => StatedTuning::free_play(test_library()).unwrap(),
        };
        match snapshot {
            None => assert_eq!(stated.state(), &source.unprepared_state(), "free play states the component's own state"),
            Some(_) => assert_eq!(stated.state().tuning, source.engine.realtime_tuning_snapshot().unwrap()),
        }
        let mut revision = stated.state().revision;
        // The tuning choices: as prepared, three key changes (one refused), and each prepared tuning.
        let mut changes: Vec<Option<(i32, i32, Option<u16>)>> = vec![None, Some((0, 1, None)), Some((1, -2, None)), Some((40, 0, None)), Some((-1, -3, None))];
        changes.extend((0..tunings.len() as u16).map(|index| Some((0, 0, Some(index)))));
        for change in changes {
            match change {
                None => {}
                Some((_, _, Some(index))) => {
                    let tuning = stated.prepared_tuning(index).expect("a prepared tuning");
                    source.engine.apply_prepared_numeric_tuning(&source.tuning_presets[usize::from(index)]).unwrap();
                    revision += 1;
                    stated.restate(tuning, revision);
                }
                Some((delta_n_per, delta_n_gen, None)) => {
                    let component = source.engine.transpose_reference_by_lattice_interval(delta_n_per, delta_n_gen);
                    let after = stated.after_key_change(delta_n_per, delta_n_gen);
                    assert_eq!(component.is_ok(), after.is_some(), "the same key changes are refused: {delta_n_per}, {delta_n_gen}");
                    if let Some(tuning) = after {
                        revision += 1;
                        stated.restate(tuning, revision);
                    }
                }
            }
            assert_eq!(stated.state().tuning, source.engine.realtime_tuning_snapshot().unwrap(), "{change:?}");
            assert_eq!(stated.state().tuning.reference_tone_hz as f32, source.engine.tuning_reference_tone().unwrap());
            for blue_axis in [-1.0f32, -0.4, 0.0, 1.0] {
                source.engine.set_blue_axis(blue_axis).unwrap();
                let expression = melo_api::ExpressionSnapshotDto { arousal: 0.0, blue_axis, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 };
                assert_eq!(source.engine.realtime_expression_snapshot().unwrap(), expression);
                for strength in [1.0f32 / 255.0, 1.0] {
                    for &(number, _, _) in &notes {
                        let sequence = 2 * compared as u64 + 1;
                        let component = source.engine.realtime_note_on_2032(number, strength, sequence, sequence, revision).unwrap();
                        let ours = stated.note_start(number, strength, &expression, sequence, sequence).expect("a reachable note starts");
                        assert_eq!(ours, component, "note {number}, {change:?}, Blue Axis {blue_axis}, strength {strength}");
                        let component_end = source.engine.realtime_note_off_2032(number, sequence + 1, sequence, revision).unwrap();
                        assert_eq!(note_end_event(sequence + 1, sequence, revision), component_end);
                        compared += 1;
                    }
                }
            }
        }
    }
    println!("compared {compared} note starts and as many note ends");
    assert!(compared > 200_000);
}

/// A stated state that the component refuses to be prepared from is
/// refused by the stated state too.
#[test]
fn the_component_and_the_stated_state_refuse_the_same_preparations() {
    let conformance: melo_api::DtSnapshotDto = (&melo_api::realtime_export_conformance_snapshot(1, true).unwrap()).into();
    assert!(StatedTuning::prepared(test_library(), &conformance, &[]).is_err(), "a definition that matches only by name");
    let (state, tunings) = prepared_states().remove(0);
    assert!(StatedTuning::prepared(test_library(), &state, &tunings).is_ok(), "a state the component is prepared from");
    for refused in [
        melo_api::DtTuningDto { generator_cents: 2500.0, ..state.tuning },
        melo_api::DtTuningDto { reference_tone_hz: 5000.0, ..state.tuning },
        melo_api::DtTuningDto { period_cents: 2600.0, ..state.tuning },
        melo_api::DtTuningDto { reference_tone_hz: 19.0, ..state.tuning },
    ] {
        let mut component = component();
        component.set_instrument(DEFAULT_SOUND_NAME).unwrap();
        let prepared = melo_api::DtTuning::try_from(refused).and_then(|tuning| component.apply_prepared_numeric_tuning(&tuning));
        assert!(prepared.is_err(), "the component refuses {refused:?}");
        assert!(StatedTuning::prepared(test_library(), &state, &[refused]).is_err(), "a prepared tuning choice {refused:?}");
        let mut initial = state.clone();
        initial.tuning = refused;
        if let Ok(initial) = melo_api::validate_realtime_snapshot(initial) {
            assert!(StatedTuning::prepared(test_library(), &initial, &[]).is_err(), "a start {refused:?}");
        }
    }
    assert!(StatedTuning::prepared(test_library(), &state, &vec![state.tuning; 257]).is_err(), "at most 256 prepared tunings");
}

/// The 32 notes of the 2032 table whose generator count is -18 are not
/// note-classes. No note-button stands for one; a debug player could send
/// one. The component starts them; the stated state refuses them, and the
/// engine then neither sounds nor records anything.
#[test]
fn a_note_outside_the_note_class_range_is_refused_cleanly() {
    let stated = StatedTuning::free_play(test_library()).unwrap();
    let expression = melo_api::ExpressionSnapshotDto { arousal: 0.0, blue_axis: 0.0, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 };
    let mut source = ComponentSource::new(None, &[]);
    for (number, _, _) in table().into_iter().filter(|(_, _, n_gen)| *n_gen == -18) {
        assert!(source.engine.realtime_note_on_2032(number, 0.5, 1, 1, 1).is_ok(), "the component starts note {number}");
        source.engine.all_off();
        assert!(stated.note_start(number, 0.5, &expression, 1, 1).is_none(), "the stated state refuses note {number}");
    }
}

/// The engine records nothing for a note outside the note-class range, and
/// takes no voice for it.
#[test]
fn the_engine_records_nothing_for_a_note_outside_the_note_class_range() {
    let outside = table().into_iter().find(|(_, _, n_gen)| *n_gen == -18).unwrap().0;
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    // MeloPresto Synth plays, with sixteen notes held: a refused note does not take a voice from one of them either.
    let mut slot = HostedSynthSlot::default();
    slot.open(&control, 1, hosted_synth(Receiver::MeloPrestoSupport, core.stated.state().clone()).unwrap());
    for step in 0..16 {
        control.enqueue_note_on_2032(note(0, step - 8), 0.9);
    }
    core.drain_commands(&control);
    while control.performance.pop().is_some() {}
    control.enqueue_note_on_2032(outside, 0.9);
    control.enqueue_note_off_2032(outside);
    let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
    core.render_frames(&control, &mut output);
    assert!(control.performance.pop().is_none(), "nothing is recorded");
    assert!(!control.performance.overflow.load(Ordering::Acquire));
    assert_eq!(core.held_notes(), 16, "no voice is taken");
}

/// The count the engine states for MeloPresto Synth is the plug-in's own:
/// the voices of the Kernel's sound-production component it is built on,
/// and of the adapter the plug-in runs it through.
#[test]
fn melopresto_synths_stated_voice_count_is_the_plug_ins_own() {
    assert_eq!(MELOPRESTO_SYNTH_VOICES, component().voice_capacity());
    let adapter = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Libraries/melo/crates/melo-synth-bridge/src/melo_synth/adapter.rs");
    let adapter = std::fs::read_to_string(adapter).expect("the adapter MeloPresto Synth runs the component through");
    assert!(adapter.contains(&format!("pub const MAX_VOICES: usize = {MELOPRESTO_SYNTH_VOICES};")), "the plug-in's adapter states another count");
    // Only MeloPresto Support's receiver states a count; a synthesizer sent notes by the shared projector states none.
    let stated = StatedTuning::free_play(test_library()).unwrap().state().clone();
    assert_eq!(hosted_synth(Receiver::MeloPrestoSupport, stated.clone()).unwrap().voice_count(), Some(MELOPRESTO_SYNTH_VOICES as u32));
    assert_eq!(hosted_synth(Receiver::Dexed, stated).unwrap().voice_count(), None);
}

/// With MeloPresto Synth open and every one of its voices held, the next
/// note takes the oldest held note's voice: that note ends first,
/// explicitly, and then the new note starts
/// (`Specs/MeloPresto_Jammer_Spec.md` section 4.6).
#[test]
fn a_note_past_melopresto_synths_voices_ends_the_oldest_held_note_explicitly() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
    let mut slot = HostedSynthSlot::default();
    slot.open(&control, 1, hosted_synth(Receiver::MeloPrestoSupport, core.stated.state().clone()).unwrap());
    assert_eq!(control.hosted_voices.load(Ordering::Acquire), MELOPRESTO_SYNTH_VOICES, "the opening states the synthesizer's count");
    let capacity = MELOPRESTO_SYNTH_VOICES;
    // One more distinct note than the synthesizer has voices, along the chain of fifths from Re0.
    let notes: Vec<u16> = (0..=capacity as i32).map(|step| note(0, step - capacity as i32 / 2)).collect();
    let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
    for held in &notes[..capacity] {
        control.enqueue_note_on_2032(*held, 0.9);
        core.render_frames(&control, &mut output);
    }
    assert_eq!(core.held_notes(), capacity);
    let mut first_token = None;
    while let Some(captured) = control.performance.pop() {
        first_token = first_token.or(captured.event.voice_token);
    }
    control.enqueue_note_on_2032(notes[capacity], 0.9);
    core.render_frames(&control, &mut output);
    assert_eq!(core.held_notes(), capacity);
    let ended = control.performance.pop().expect("a note end for the voice taken");
    assert_eq!(ended.event.kind, melo_api::ExportEventKindDto::NoteEnd);
    assert_eq!(ended.event.voice_token, first_token);
    let started = control.performance.pop().expect("a note start for the new note");
    assert_eq!(started.event.kind, melo_api::ExportEventKindDto::NoteStart);
    assert_eq!(started.event.sequence, ended.event.sequence + 1);
    assert!(control.performance.pop().is_none());
    assert!(!control.performance.overflow.load(Ordering::Acquire));
    let held: Vec<u16> = core.performance_voices.iter().flatten().map(|(held, _)| *held).collect();
    assert!(!held.contains(&notes[0]) && held.contains(&notes[capacity]));
}

/// A synthesizer that states no voice count is given no limit by the
/// engine: with no hosted synthesizer open (a MIDI destination alone, or
/// none) and with one sent notes by the shared projector (Dexed), a note past
/// sixteen ends no held note. Every note is recorded, up to the 64 held notes
/// the engine keeps a record of; the note past those is not recorded and the
/// performance record is marked.
#[test]
fn a_synthesizer_that_states_no_voice_count_is_given_no_limit() {
    for receiver in [Receiver::None, Receiver::Dexed] {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        let mut slot = HostedSynthSlot::default();
        if let Some(synth) = hosted_synth(receiver, core.stated.state().clone()) {
            slot.open(&control, 1, synth);
        }
        assert_eq!(control.hosted_voices.load(Ordering::Acquire), 0, "{receiver:?} states no count");
        let notes: Vec<u16> = reachable().into_iter().map(|(number, _, _)| number).step_by(13).take(65).collect();
        let mut output = vec![(0.0, 0.0); 64];
        for (index, held) in notes[..64].iter().enumerate() {
            control.enqueue_note_on_2032(*held, 0.9);
            core.render_frames(&control, &mut output);
            let recorded = control.performance.pop().expect("each note is recorded");
            assert_eq!(recorded.event.kind, melo_api::ExportEventKindDto::NoteStart, "{receiver:?}: note {index} ends no other");
            assert!(control.performance.pop().is_none());
        }
        assert_eq!(core.held_notes(), 64);
        assert!(!control.performance.overflow.load(Ordering::Acquire));
        control.enqueue_note_on_2032(notes[64], 0.9);
        core.render_frames(&control, &mut output);
        assert!(control.performance.pop().is_none(), "the engine keeps a record of 64 held notes and no more");
        assert!(control.performance.overflow.swap(false, Ordering::AcqRel), "and marks the performance record");
        assert_eq!(core.held_notes(), 64);
    }
}

/// A released hosted synthesizer's count no longer limits the notes.
#[test]
fn a_synthesizers_voice_count_goes_when_it_is_released() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
    let mut slot = HostedSynthSlot::default();
    slot.open(&control, 1, hosted_synth(Receiver::MeloPrestoSupport, core.stated.state().clone()).unwrap());
    slot.release(&control, 1);
    let mut output = vec![(0.0, 0.0); 64];
    core.render_frames(&control, &mut output);
    assert!(!control.hosted_active.load(Ordering::Acquire));
    for step in 0..=MELOPRESTO_SYNTH_VOICES as i32 {
        control.enqueue_note_on_2032(note(0, step - 8), 0.9);
        core.render_frames(&control, &mut output);
    }
    assert_eq!(core.held_notes(), MELOPRESTO_SYNTH_VOICES + 1, "one more than MeloPresto Synth's voices, and none was ended");
    let mut kinds = Vec::new();
    while let Some(captured) = control.performance.pop() {
        kinds.push(captured.event.kind);
    }
    assert!(kinds.iter().all(|kind| *kind == melo_api::ExportEventKindDto::NoteStart), "{kinds:?}");
}

/// The record of a change of tuning. The Kernel gives no such record through
/// `melo-api` to compare with, so it is held to the Kernel's record of a
/// note's end (the component's), which it must equal in every field but the
/// two that make it a change of tuning: its kind, and that it names no
/// voice. And it is held to what reads it: a MIDI port sends nothing for it,
/// and MeloPresto Support states the tuning recorded with it.
#[test]
fn the_record_of_a_change_of_tuning_is_a_kernel_record_of_its_own_kind_with_no_voice() {
    let mut source = ComponentSource::new(None, &[]);
    for (sequence, revision) in [(1u64, 1u64), (7, 3), (u64::MAX - 1, 12_345)] {
        let started = source.engine.realtime_note_on_2032(note(0, 0), 0.5, sequence, sequence, revision).unwrap();
        assert_eq!(started.snapshot_revision, revision);
        let ended = source.engine.realtime_note_off_2032(note(0, 0), sequence, sequence, revision).unwrap();
        let wanted = melo_api::ExportEventDto { kind: melo_api::ExportEventKindDto::Snapshot, voice_token: None, ..ended };
        assert_eq!(tuning_event(sequence, revision), wanted);
        source.engine.all_off();
    }
    let event = tuning_event(5, 2);
    let (mut plain, _) = crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
    assert!(plain.packets_for(&event).is_empty(), "a change of tuning is no note for a MIDI port");
    // MeloPresto Support: the first tuning recorded states the whole state, the next one a tuning update.
    let stated = StatedTuning::free_play(test_library()).unwrap();
    let mut synth = hosted_synth(Receiver::MeloPrestoSupport, stated.state().clone()).unwrap();
    assert!(synth.awaits_state());
    synth.queue_recorded(&tuning_event(0, 1), Some(stated.state().tuning));
    let mut words = [0i32; 4096];
    assert!(synth.take_into(&mut words) > 0);
    assert!(!synth.awaits_state(), "the transmitted record with its tuning states the state");
    let moved = stated.after_key_change(0, 1).unwrap();
    synth.queue_recorded(&tuning_event(1, 2), Some(moved));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while synth.take_into(&mut words) == 0 {
        assert!(std::time::Instant::now() < deadline, "a later tuning update never arrived");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// One step of a scripted performance.
#[derive(Clone, Copy, Debug)]
enum Step {
    On(i32, i32, f32),
    Off(i32, i32),
    /// A note number as a debug player could send it.
    OnNumber(u16),
    Key(i32, i32),
    Preset(i32),
    AllOff,
    /// Lean, bow and swivel, each as a fraction of its full travel.
    Motion(f32, f32, f32),
    /// The hosted synthesizer of the run is opened here, not at the start.
    OpenHosted,
    /// The output stream stops and starts again with no new preparation:
    /// the audio core is built again.
    Restart,
}

fn sample(timestamp: i64, bow: f32, swivel: f32, lean: f32) -> NeutralMotionSample {
    let (roll, pitch, yaw) = (bow * MOTION_CONTROL_RANGE_RAD, swivel * MOTION_CONTROL_RANGE_RAD, lean * MOTION_CONTROL_RANGE_RAD);
    let (sr, cr) = (roll * 0.5).sin_cos();
    let (sp, cp) = (pitch * 0.5).sin_cos();
    let (sy, cy) = (yaw * 0.5).sin_cos();
    NeutralMotionSample::new(timestamp, true, cr * cp * cy + sr * sp * sy, sr * cp * cy - cr * sp * sy, cr * sp * cy + sr * cp * sy, cr * cp * sy - sr * sp * cy, 0)
}

/// The performances of the feed tests (a note, its release, all notes off,
/// a note after it), played with a chord, a held Blue Note bent by the Blue
/// Axis, key changes (one refused), prepared tuning choices (one refused),
/// motion, a note played twice, a release of a note not held, a note number
/// the table does not hold, and then a run of notes along the chain of
/// fifths with releases between.
///
/// That run is 24 notes long where `past_sixteen` is true and 12 where it is
/// false. `past_sixteen` is true for MeloPresto Synth alone
/// (`Receiver::MeloPrestoSupport`). With no hosted synthesizer
/// (`Receiver::None`) and with Dexed (`Receiver::Dexed`) the run is 12 notes,
/// not 24, and this is why. The comparison is against the component, which
/// has sixteen voices and takes the oldest at the seventeenth note. The
/// engine applies that count only for a receiver that states it, and only
/// MeloPresto Synth does. A synthesizer that states no count is given no
/// limit, so past sixteen held notes the engine's records for those two
/// receivers differ from the component's by design: the component ends a
/// note the engine keeps. Twelve notes pass no receiver's count, so every
/// record of the run is the same in both and can be compared. What the
/// engine does past sixteen for those two receivers is held by its own test,
/// `a_synthesizer_that_states_no_voice_count_is_given_no_limit`. Before the
/// engine's own synthesizer was removed the run was 24 notes for every
/// receiver, because the engine's own voice count then applied to all.
/// Notes 13 to 24 of the run, and the motion step inside them, are therefore
/// compared with the component for MeloPresto Synth alone.
fn performance(past_sixteen: bool) -> Vec<Step> {
    use Step::*;
    let mut steps = vec![
        Motion(0.0, 0.0, 0.0),
        On(0, 0, 0.9),
        Off(0, 0),
        On(0, 0, 0.9),
        AllOff,
        On(0, 1, 0.9),
        On(0, 0, 0.5),
        On(1, -4, 0.7),
        On(3, -5, 0.8),
        Motion(0.6, 0.0, 0.0),
        Motion(1.5, 0.3, 0.2),
        Key(0, 1),
        Motion(-0.7, 0.5, -0.4),
        On(2, -1, 1.0),
        Key(1, -2),
        Key(40, 0),
        Preset(0),
        On(0, 4, 0.3),
        Preset(1),
        Preset(7),
        Motion(0.0, 0.0, 0.0),
        Off(3, -5),
        On(0, 1, 0.9),
        Off(5, 5),
        OnNumber(u16::MAX),
        Off(0, 1),
        Key(-1, 3),
    ];
    // Twenty-four notes along the chain of fifths, with releases between:
    // MeloPresto Synth's sixteen voices are passed and voices are taken.
    // Otherwise twelve, which no receiver's count is passed by; see above
    // for why the other receivers are not played the twenty-four.
    for step in 0..if past_sixteen { 24 } else { 12 } {
        steps.push(On(step % 3, step - 12, 0.4 + 0.02 * step as f32));
        if step % 5 == 4 {
            steps.push(Off((step - 2) % 3, step - 14));
        }
        if step == 17 {
            steps.push(Motion(0.9, 0.1, 0.6));
        }
    }
    steps.extend([Key(0, -1), Preset(2), Motion(-1.2, 0.0, 0.0), AllOff, On(0, 0, 0.9), Off(0, 0)]);
    steps
}

/// What one run of a performance gave each output.
#[derive(Debug, Default, PartialEq)]
struct Outputs {
    performance: Vec<String>,
    overflow: Vec<bool>,
    port_events: Vec<String>,
    plain_bytes: Vec<melo_realtime_session::MidiPortPacket>,
    mpe_bytes: Vec<melo_realtime_session::MidiPortPacket>,
    hosted_words: Vec<i32>,
    /// Whether every frame of every callback was silent.
    silent: bool,
    labels: Vec<String>,
}

const MPE_PROFILES: &str = r#"[{"schema_version": "melo-receiver-profile/v2", "profile_id": "mpe-port", "display_name": "MPE port",
    "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
    "basic_midi_policy": "polyphonic_quantized",
    "endpoint_match": {"stable_id_prefix": "MPE Synth", "firmware_prefix": null, "route_prefix": null},
    "facts": [{"domain": "protocols", "key": "midi1", "value": true},
              {"domain": "microtuning", "key": "mpe", "value": true},
              {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"},
              {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 24},
              {"domain": "microtuning", "key": "mpe_pitch_bend_range_settable", "value": false}],
    "source_evidence": ["test"]}]"#;

const MELOPRESTO_SUPPORT_PROFILES: &str = r#"[{"schema_version": "melo-receiver-profile/v2", "profile_id": "melopresto-synth-aap-test", "display_name": "MeloPresto Synth (test)",
    "voice_count": 16,
    "profile_kind": "built_in", "category": "melo_compatible", "voice_allocation_policy": "omit_new_note",
    "basic_midi_policy": "polyphonic_quantized",
    "endpoint_match": {"stable_id_prefix": "org.melopresto.synth.aap/urn:org.melopresto/synth", "firmware_prefix": "0.1.0 (1)", "route_prefix": "aap"},
    "facts": [{"domain": "protocols", "key": "aap_midi_ump", "value": true},
              {"domain": "protocols", "key": "midi2", "value": true},
              {"domain": "microtuning", "key": "melo_native_midi2", "value": true}],
    "source_evidence": ["test"]}]"#;

const DEXED_PROFILE: &str = include_str!("../../../../realtime-export/profiles/dexed-aap-0-9.json");

#[derive(Clone, Copy, Debug, PartialEq)]
enum Receiver {
    /// No hosted synthesizer: the silent state, in which the notes are still recorded and sent to a MIDI port.
    None,
    /// Dexed through AAP (Audio Plugins For Android), sent MPE (MIDI Polyphonic Expression).
    Dexed,
    /// MeloPresto Synth through AAP, sent MeloPresto Support.
    MeloPrestoSupport,
}

fn hosted_synth(receiver: Receiver, stated: melo_api::DtSnapshotDto) -> Option<crate::hosted_synth::JammerHostedSynth> {
    match receiver {
        Receiver::None => None,
        Receiver::Dexed => Some(
            crate::hosted_synth::JammerHostedSynth::open_aap("org.androidaudioplugin.ports.juce.dexed", "juceaap:44657864", "1.0.0", 130, true, &format!("[{DEXED_PROFILE}]")).unwrap().0,
        ),
        Receiver::MeloPrestoSupport => Some(
            crate::hosted_synth::JammerHostedSynth::open_aap_stated("org.melopresto.synth.aap", "urn:org.melopresto/synth", "0.1.0", 1, true, MELOPRESTO_SUPPORT_PROFILES, || Ok(stated)).unwrap().0,
        ),
    }
}

/// One side of a comparison: the engine, or the source that asked the component.
trait Source {
    fn render(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]);
    /// The stream starts again with no new preparation: the core is built
    /// again from the start state, and the Reference Pitch takes the start's name.
    fn restart(&mut self, control: &AudioSharedControl);
}

struct Ours {
    core: JammerAudioCore,
    rate: f32,
    snapshot: Option<melo_api::DtSnapshotDto>,
    tunings: Vec<melo_api::DtTuningDto>,
}

impl Source for Ours {
    fn render(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]) {
        self.core.render_frames(control, output);
    }
    /// What the app does: `native_stop` (the motion sample forgotten, Shift
    /// released, all notes off, the stream and its core dropped), then
    /// `start`, which builds the stream's core by `stream_core`.
    fn restart(&mut self, control: &AudioSharedControl) {
        control.invalidate_motion_sample();
        control.set_shift_active(false);
        control.request_all_off();
        let (core, start_name) = stream_core(self.rate, test_library(), self.snapshot.as_ref(), &self.tunings, control).unwrap();
        self.core = core;
        if let Some(reference_hz) = start_name {
            control.reference.restarted(reference_hz);
        }
    }
}

struct Theirs {
    source: ComponentSource,
    rate: f32,
    snapshot: Option<melo_api::DtSnapshotDto>,
    tunings: Vec<melo_api::DtTuningDto>,
}

impl Source for Theirs {
    fn render(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]) {
        self.source.render_frames(control, output);
    }
    /// The reference for a restart: the source that asked the component,
    /// whose stream never stopped, told what `native_stop` tells (the
    /// motion sample forgotten, Shift released, all notes off). A stop and
    /// start must undo nothing more.
    fn restart(&mut self, control: &AudioSharedControl) {
        control.invalidate_motion_sample();
        control.set_shift_active(false);
        control.request_all_off();
    }
}

/// Plays `steps` on one source, one block after each step, and gathers what
/// each output received. The hosted synthesizer is opened at the start, or
/// at the step `OpenHosted`, and is given `stated`, as the app gives it the
/// state it prepared (or free play's).
fn play(source: &mut dyn Source, control: &AudioSharedControl, receiver: Receiver, stated: melo_api::DtSnapshotDto, steps: &[Step]) -> Outputs {
    let mut outputs = Outputs { silent: true, ..Outputs::default() };
    let mut slot = HostedSynthSlot::default();
    let mut to_open = hosted_synth(receiver, stated);
    if !steps.iter().any(|step| matches!(step, Step::OpenHosted)) {
        if let Some(synth) = to_open.take() {
            slot.open(control, 1, synth);
        }
    }
    control.port_active.store(true, Ordering::Release);
    let (mut plain, _) = crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
    let (mut mpe, _) = crate::midi_port::JammerMidiPort::open("MPE Synth", "2.0", "android-midi:7:MIDI1_BYTES", "MIDI1_BYTES", MPE_PROFILES, "").unwrap();
    control.reference.restarted(f32::NAN);
    let mut block = vec![(0.0, 0.0); 192];
    let mut words = [0i32; 4096];
    for (index, step) in steps.iter().enumerate() {
        let at = 1_000 * (index as u64 + 1);
        match *step {
            Step::On(n_per, n_gen, strength) => control.enqueue_note_on_at(note(n_per, n_gen), strength, at),
            Step::Off(n_per, n_gen) => control.enqueue_note_off_at(note(n_per, n_gen), at),
            Step::OnNumber(number) => control.enqueue_note_on_at(number, 0.9, at),
            Step::Key(delta_n_per, delta_n_gen) => assert!(control.enqueue_reference_transpose_at(delta_n_per, delta_n_gen, at)),
            Step::Preset(index) => assert!(control.enqueue_tuning_preset_at(index, at)),
            Step::AllOff => control.request_all_off(),
            Step::Motion(lean, bow, swivel) => control.submit_motion_sample(sample(at as i64, bow, swivel, lean)),
            Step::OpenHosted => {
                if let Some(synth) = to_open.take() {
                    slot.open(control, 1, synth);
                }
            }
            Step::Restart => source.restart(control),
        }
        block.fill((9.0, 9.0));
        source.render(control, &mut block);
        outputs.silent &= block.iter().all(|frame| *frame == (0.0, 0.0));
        while let Some(captured) = control.performance.pop() {
            outputs.performance.push(format!("{:?} at {} tuning {:?} preset {:?} interval {:?}", captured.event, captured.captured_ns, captured.tuning, captured.preset_index, captured.reference_interval));
        }
        outputs.overflow.push(control.performance.overflow.swap(false, Ordering::AcqRel));
        while let Some(captured) = control.port_events.pop() {
            outputs.port_events.push(format!("{:?} at {}", captured.event, captured.captured_ns));
            outputs.plain_bytes.extend(plain.packets_for(&captured.event));
            outputs.mpe_bytes.extend(mpe.packets_for(&captured.event));
        }
        // Both independent musical sources see precisely the same scheduler
        // clock. Wall-clock pacing would make a CPU load change which of two
        // continuous controls becomes due first, even on the same channel.
        let mut virtual_ns = (index as u64 + 1) * 1_000_000_000;
        let deadline = virtual_ns + 999_000_000;
        loop {
            if let Some(synth) = slot.synth.as_mut() { synth.set_test_elapsed_ns(virtual_ns); }
            let written = slot.take(control, 1, &mut words);
            if written == 0 {
                if !slot.synth.as_ref().is_some_and(|s| s.has_pending_continuous()) { break; }
                assert!(virtual_ns < deadline, "continuous state did not converge");
            }
            outputs.hosted_words.extend_from_slice(&words[..written]);
            virtual_ns += 1_000_000;
        }
        outputs.labels.push(note_pitch_labels_json(control, "[0,0,0,1,3,-5]").unwrap());
    }
    outputs
}

/// Plays `steps` on the engine and on the source that asked the component,
/// each with its own outputs, at `rate`, and requires every output to be
/// the same. Returns the engine's.
fn compare(snapshot: Option<&melo_api::DtSnapshotDto>, tunings: &[melo_api::DtTuningDto], receiver: Receiver, steps: &[Step], rate: f32) -> Outputs {
    let source = ComponentSource::new_at(rate, snapshot, tunings);
    // The state a MeloPresto Support receiver was sent: the one the
    // component was prepared from, with the tuning it then held.
    let source_state = match snapshot {
        Some(snapshot) => {
            let mut actual = snapshot.clone();
            actual.tuning = source.engine.realtime_tuning_snapshot().unwrap();
            melo_api::validate_realtime_snapshot(actual).unwrap()
        }
        None => source.unprepared_state(),
    };
    let core = JammerAudioCore::new_prepared_bank(rate, test_library(), snapshot, tunings).unwrap();
    let core_state = match snapshot {
        Some(snapshot) => StatedTuning::prepared(test_library(), snapshot, tunings).unwrap().state().clone(),
        None => melo_realtime_session::melo_support_unprepared_state(&crate::stated_tuning::default_sound_tuning(test_library()).unwrap()).unwrap(),
    };
    assert_eq!(core_state, source_state);
    let revision = snapshot.map_or(1, |state| state.revision);
    let (source_control, core_control) = (AudioSharedControl::new(), AudioSharedControl::new());
    for control in [&source_control, &core_control] {
        control.performance_revision.store(revision, Ordering::Release);
    }
    let mut ours = Ours { core, rate, snapshot: snapshot.cloned(), tunings: tunings.to_vec() };
    let mut theirs = Theirs { source, rate, snapshot: snapshot.cloned(), tunings: tunings.to_vec() };
    let our_outputs = play(&mut ours, &core_control, receiver, core_state, steps);
    let their_outputs = play(&mut theirs, &source_control, receiver, source_state, steps);
    assert_eq!(our_outputs.performance, their_outputs.performance, "{receiver:?}, {snapshot:?}");
    assert_eq!(our_outputs.overflow, their_outputs.overflow, "{receiver:?}: the same refusals mark the performance record");
    assert_eq!(our_outputs.port_events, their_outputs.port_events);
    assert_eq!(our_outputs.plain_bytes, their_outputs.plain_bytes);
    assert_eq!(our_outputs.mpe_bytes, their_outputs.mpe_bytes);
    assert_eq!(our_outputs.hosted_words, their_outputs.hosted_words, "{receiver:?}");
    assert_eq!(our_outputs.labels, their_outputs.labels);
    // No hosted frame is pushed in these runs: the engine's stream is silent throughout, whatever is
    // played, while the oracle's component sounds.
    assert!(our_outputs.silent, "{receiver:?}: the engine made a sound of its own");
    assert!(!their_outputs.silent, "{receiver:?}: the oracle's component did not sound, so the comparison would prove nothing");
    assert_eq!(core_control.performance_revision.load(Ordering::Acquire), source_control.performance_revision.load(Ordering::Acquire));
    our_outputs
}

fn runs() -> Vec<(Option<melo_api::DtSnapshotDto>, Vec<melo_api::DtTuningDto>)> {
    let mut runs: Vec<(Option<melo_api::DtSnapshotDto>, Vec<melo_api::DtTuningDto>)> = vec![(None, Vec::new())];
    runs.extend(prepared_states().into_iter().map(|(state, tunings)| (Some(state), tunings)));
    runs
}

const RECEIVERS: [Receiver; 3] = [Receiver::None, Receiver::Dexed, Receiver::MeloPrestoSupport];

/// A scripted performance, under each stated state, to each receiver: the
/// performance record, the bytes for a MIDI port (plain MIDI 1.0 and MPE),
/// the words for a hosted synthesizer (Dexed and MeloPresto Synth) and the
/// names of the pitches on the note-buttons are those of the source that
/// asked the component, and the engine's own stream is silent.
#[test]
fn a_scripted_performance_reaches_every_output_as_the_components_did() {
    let mut counted = (0usize, 0usize, 0usize);
    for (snapshot, tunings) in &runs() {
        for receiver in RECEIVERS {
            let steps = performance(receiver == Receiver::MeloPrestoSupport);
            let ours = compare(snapshot.as_ref(), tunings, receiver, &steps, DEFAULT_SAMPLE_RATE);
            assert!(ours.performance.iter().any(|event| event.contains("NoteEnd")));
            assert_eq!(ours.hosted_words.is_empty(), receiver == Receiver::None);
            counted.0 += ours.performance.len();
            counted.1 += ours.plain_bytes.len() + ours.mpe_bytes.len();
            counted.2 += ours.hosted_words.len();
        }
    }
    println!("compared {} performance records, {} MIDI port packets, {} hosted words", counted.0, counted.1, counted.2);
}

/// The same performance with the output stream at rates other than 48 kHz.
#[test]
fn the_performance_is_the_same_at_other_sample_rates() {
    for rate in [44_100.0, 96_000.0, 16_000.0] {
        for (snapshot, tunings) in runs().iter().take(2) {
            for receiver in [Receiver::None, Receiver::MeloPrestoSupport] {
                let steps = performance(receiver == Receiver::MeloPrestoSupport);
                let ours = compare(snapshot.as_ref(), tunings, receiver, &steps, rate);
                assert!(!ours.performance.is_empty());
            }
        }
    }
}

/// A hosted synthesizer opened in the middle of a performance, after key
/// changes and a prepared tuning choice: it is given the prepared (or free
/// play's) state, then the tuning the performance is at, and the notes
/// after are recorded for it as for the component.
#[test]
fn a_hosted_synthesizer_opened_after_key_changes_is_given_the_tuning_the_performance_is_at() {
    use Step::*;
    let steps = vec![
        On(0, 0, 0.9), Key(0, 1), Off(0, 0), Key(1, -2), Preset(0), On(0, 1, 0.8),
        OpenHosted,
        On(3, -5, 0.7), Motion(0.0, 0.0, 0.0), Motion(1.0, 0.0, 0.0), Key(0, -1), Off(3, -5), Off(0, 1), On(1, 2, 0.6), Off(1, 2),
    ];
    for (snapshot, tunings) in runs() {
        let steps: Vec<Step> = steps.iter().copied().filter(|step| !matches!(step, Preset(_)) || !tunings.is_empty()).collect();
        for receiver in [Receiver::Dexed, Receiver::MeloPrestoSupport] {
            let ours = compare(snapshot.as_ref(), &tunings, receiver, &steps, DEFAULT_SAMPLE_RATE);
            assert!(!ours.hosted_words.is_empty(), "{receiver:?}: the receiver is sent words after it opens");
        }
    }
}

/// A Blue Note held first, the Blue Axis off centre, and fifteen more notes,
/// with MeloPresto Synth playing: the seventeenth takes the Blue Note's
/// voice, and the Blue Note ends first.
#[test]
fn a_blue_note_taken_while_the_blue_axis_is_off_centre_ends_as_the_components_did() {
    use Step::*;
    let mut steps = vec![Motion(0.0, 0.0, 0.0), On(3, -5, 0.8), Motion(0.8, 0.0, 0.0)];
    steps.extend((0..15).map(|step| On(0, step - 7, 0.6)));
    steps.extend([Motion(-0.6, 0.0, 0.0), On(1, 8, 0.6), Motion(0.0, 0.0, 0.0), AllOff]);
    for (snapshot, tunings) in runs().iter().take(2) {
        let ours = compare(snapshot.as_ref(), tunings, Receiver::MeloPrestoSupport, &steps, DEFAULT_SAMPLE_RATE);
        let blue_start = ours.performance.iter().find(|event| event.contains("nGen: -5")).expect("the Blue Note starts");
        let token = blue_start.split("voice_token: Some(").nth(1).unwrap().split(')').next().unwrap();
        let ended = ours.performance.iter().position(|event| event.contains("NoteEnd") && event.contains(&format!("voice_token: Some({token})"))).expect("the Blue Note is ended explicitly");
        assert!(ours.performance[ended + 1].contains("NoteStart"), "and the new note starts right after it");
    }
}

/// A stop and start of the sound stream with no new preparation (the app
/// sent to the background and brought back) undoes nothing the jammist
/// did. The key changes and the prepared tuning choice stay: the stated
/// state holds that tuning, the records after the restart carry it,
/// their revision and their numbering go on, the pitch names on the
/// note-buttons stay, and a hosted synthesizer is told nothing new. What was
/// held ends, as all notes off ends it. The reference is the source
/// that never stopped, told what the stop tells (owner may overturn: the
/// coordinator's ruling of 2026-11-25).
#[test]
fn a_restart_keeps_the_tuning_the_performance_was_at() {
    use Step::*;
    let steps = vec![
        Motion(0.0, 0.0, 0.0), On(0, 0, 0.9), Key(0, 1), On(3, -5, 0.8), Motion(0.7, 0.2, 0.0), Key(1, -2), Preset(0), Off(0, 0),
        Restart,
        On(0, 0, 0.9), On(3, -5, 0.7), Motion(0.0, 0.0, 0.0), Motion(-0.5, 0.0, 0.0), Key(0, -1), Off(0, 0), Preset(1), On(1, 2, 0.6),
        Restart, Restart,
        On(0, 1, 0.5), Off(0, 1), Key(-1, 2), On(0, 0, 0.9),
    ];
    for (snapshot, tunings) in runs() {
        let steps: Vec<Step> = steps.iter().copied().filter(|step| !matches!(step, Preset(_)) || tunings.len() >= 2).collect();
        for receiver in RECEIVERS {
            let ours = compare(snapshot.as_ref(), &tunings, receiver, &steps, DEFAULT_SAMPLE_RATE);
            assert!(ours.performance.iter().filter(|event| event.contains("NoteStart")).count() >= 6);
        }
    }
}

/// A new preparation (a lesson, the phone link) replaces the tuning a
/// restart keeps, and a jammer started afresh (a new process: new shared
/// control) begins at the default sound's tuning.
#[test]
fn a_new_preparation_or_a_fresh_start_begins_at_its_own_start() {
    let (state, tunings) = prepared_states().remove(0);
    let control = AudioSharedControl::new();
    control.performance_revision.store(state.revision, Ordering::Release);
    let (mut core, _) = stream_core(DEFAULT_SAMPLE_RATE, test_library(), Some(&state), &tunings, &control).unwrap();
    assert!(control.enqueue_reference_transpose_at(0, 1, 1));
    core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
    let moved = core.stated.state().tuning;
    drop(core);
    let (core, start_name) = stream_core(DEFAULT_SAMPLE_RATE, test_library(), Some(&state), &tunings, &control).unwrap();
    assert_eq!((core.stated.state().tuning, start_name), (moved, None), "a restart keeps the tuning and its name");
    control.forget_performance_tuning();
    let (core, start_name) = stream_core(DEFAULT_SAMPLE_RATE, test_library(), Some(&state), &tunings, &control).unwrap();
    let start = StatedTuning::prepared(test_library(), &state, &tunings).unwrap().state().tuning;
    assert_eq!(core.stated.state().tuning, start, "a new preparation starts at its own start");
    assert_eq!(start_name, Some(start.reference_tone_hz as f32));
    let fresh = AudioSharedControl::new();
    let (core, _) = stream_core(DEFAULT_SAMPLE_RATE, test_library(), None, &[], &fresh).unwrap();
    assert_eq!(core.stated.state(), StatedTuning::free_play(test_library()).unwrap().state());
}

/// Voice taking: with every voice MeloPresto Synth states held, the next
/// note takes the voice of the oldest held note, which ends first. The notes
/// taken, and their order, are the component's (the plug-in's own), through
/// a long performance of starts and releases.
#[test]
fn melopresto_synth_has_the_same_notes_taken_in_the_same_order_as_the_component() {
    let mut source = ComponentSource::new(None, &[]);
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let (source_control, core_control) = (AudioSharedControl::new(), AudioSharedControl::new());
    // MeloPresto Synth is open for the engine, which so has its stated count.
    let mut slot = HostedSynthSlot::default();
    slot.open(&core_control, 1, hosted_synth(Receiver::MeloPrestoSupport, core.stated.state().clone()).unwrap());
    let mut words = [0i32; 4096];
    let notes = reachable();
    let mut block = vec![(0.0, 0.0); 64];
    let (mut taken_ours, mut taken_theirs) = (Vec::new(), Vec::new());
    // A fixed pseudo-random walk over the reachable notes: mostly starts, some releases.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    for index in 0..3_000u64 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let (number, _, _) = notes[(state % notes.len() as u64) as usize];
        for control in [&source_control, &core_control] {
            if state % 4 == 0 {
                control.enqueue_note_off_at(number, index);
            } else {
                control.enqueue_note_on_at(number, 0.8, index);
            }
        }
        // Rendering lets the component's released voices ring out at different times.
        source.render_frames(&source_control, &mut block);
        core.render_frames(&core_control, &mut block);
        while slot.take(&core_control, 1, &mut words) > 0 {}
        for (control, taken) in [(&source_control, &mut taken_theirs), (&core_control, &mut taken_ours)] {
            let mut events = Vec::new();
            while let Some(captured) = control.performance.pop() {
                events.push(captured.event);
            }
            // A note end in the same block as a note start that was not asked
            // for by a release: the voice taken.
            for pair in events.windows(2) {
                if pair[0].kind == melo_api::ExportEventKindDto::NoteEnd && pair[1].kind == melo_api::ExportEventKindDto::NoteStart && pair[1].sequence == pair[0].sequence + 1 && state % 4 != 0 {
                    taken.push(pair[0].voice_token);
                }
            }
            taken.push(None);
            taken.extend(events.iter().map(|event| event.voice_token));
        }
        assert_eq!(source.performance_voices, core.performance_voices, "step {index}");
    }
    assert_eq!(taken_ours, taken_theirs);
    assert!(core.held_notes() <= MELOPRESTO_SYNTH_VOICES);
    println!("{} records compared", taken_ours.len());
}

/// After a key change and a prepared tuning choice the stated tuning is the
/// tuning the component holds when it is given the same: the prepared
/// tuning as a binary32 projection, which is what MeloPresto Synth sounds.
#[test]
fn the_stated_tuning_is_the_tuning_the_component_holds_after_the_same_changes() {
    let (state, tunings) = prepared_states().remove(0);
    let mut core = JammerAudioCore::new_prepared_bank(DEFAULT_SAMPLE_RATE, test_library(), Some(&state), &tunings).unwrap();
    let mut source = ComponentSource::new(Some(&state), &tunings);
    let (control, source_control) = (AudioSharedControl::new(), AudioSharedControl::new());
    for control in [&control, &source_control] {
        control.enqueue_note_on_2032(note(0, 0), 0.9);
        assert!(control.enqueue_reference_transpose_at(0, 1, 0));
        assert!(control.enqueue_tuning_preset_at(1, 0));
    }
    core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
    source.render_frames(&source_control, &mut [(0.0, 0.0); BLOCK_SIZE]);
    assert_eq!(source.engine.realtime_tuning_snapshot().unwrap(), core.stated.state().tuning);
    let held = StatedTuning::prepared(test_library(), &state, &tunings).unwrap().prepared_tuning(1).unwrap();
    assert_eq!(core.stated.state().tuning, held, "the second prepared tuning, as MeloPresto Synth holds it");
    assert_ne!(held, tunings[1], "which is its binary32 projection");
}

/// The library MeloPresto Jammer ships holds no sound production: no source
/// file of this crate, outside its tests, names the Kernel's
/// sound-production component, what prepares it, or a crate it renders
/// with. Only this crate's tests may name the component, as the oracle the
/// stated facts are held to. `tools/check_jammer_no_sound_production.py`
/// proves the same of the linked library.
#[test]
fn the_shipped_engine_names_no_sound_production() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut read = 0;
    let mut named = Vec::new();
    for entry in std::fs::read_dir(&src).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        // A file of tests alone is a `#[cfg(test)]` module of the file that names it.
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(src.join(&name)).unwrap();
        let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
        read += 1;
        for forbidden in ["ModalEngine", "modal_engine", "prepare_modal_realtime_snapshot", "render_stereo", "melo_sound::", "dt_synth", "dt_sound", "preparation_check"] {
            if code.contains(forbidden) {
                named.push(format!("{name} names `{forbidden}`"));
            }
        }
    }
    assert!(read >= 10, "the engine's source files were read");
    assert!(named.is_empty(), "outside its tests the engine names sound production:\n  {}", named.join("\n  "));
}

/// The expression a note record carries: the motion values the engine last
/// took up, which are the values the component reports when it is told the
/// same, over a grid of every motion value through its whole travel.
#[test]
fn the_stated_expression_is_the_expression_the_component_reports() {
    let mut source = ComponentSource::new(None, &[]);
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let (source_control, core_control) = (AudioSharedControl::new(), AudioSharedControl::new());
    let mut differences = Vec::new();
    let mut compared = 0;
    let steps = 23;
    for a in 0..=steps {
        for b in 0..=2 * steps {
            for v in (0..=steps).step_by(2) {
                for t in (0..=steps).step_by(3) {
                    let controls = MotionExpressionControls {
                        arousal: a as f32 / steps as f32,
                        blue_axis: b as f32 / steps as f32 - 1.0,
                        motion_vibrato_intensity: v as f32 / steps as f32,
                        tremolo_intensity: t as f32 / steps as f32,
                    };
                    source.apply_motion_controls(&source_control, controls);
                    core.apply_motion_controls(&core_control, controls);
                    let reported = source.engine.realtime_expression_snapshot().unwrap();
                    if reported != core.stated_expression() {
                        differences.push((controls, reported));
                    }
                    compared += 1;
                }
            }
        }
    }
    println!("compared {compared} motion states; {} differ", differences.len());
    assert!(differences.is_empty(), "{} of {compared} differ, first {:?}", differences.len(), differences.first());
}

/// The one place the two differ, kept for the owner: the component keeps
/// its arousal when it is told to move it by less than 0.001 (the Kernel's
/// own dead band in `melo_sound::ModalEngine::set_arousal`), and the engine
/// states the arousal it took up. Making the record equal would copy that
/// arithmetic into the app, so the record states the engine's value; the
/// difference is below 0.001 of arousal and no pitch depends on it.
#[test]
fn the_record_states_the_arousal_the_engine_took_up_inside_the_components_dead_band() {
    let mut source = ComponentSource::new(None, &[]);
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let (source_control, core_control) = (AudioSharedControl::new(), AudioSharedControl::new());
    for controls in [
        MotionExpressionControls { arousal: 0.5, blue_axis: 0.0, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 },
        MotionExpressionControls { arousal: 0.5005, blue_axis: 0.1, motion_vibrato_intensity: 0.3, tremolo_intensity: 0.7 },
    ] {
        source.apply_motion_controls(&source_control, controls);
        core.apply_motion_controls(&core_control, controls);
    }
    let reported = source.engine.realtime_expression_snapshot().unwrap();
    let stated = core.stated_expression();
    assert_eq!((reported.arousal, stated.arousal), (0.5, 0.5005));
    assert_eq!(
        (reported.blue_axis, reported.motion_vibrato_intensity, reported.tremolo_intensity),
        (stated.blue_axis, stated.motion_vibrato_intensity, stated.tremolo_intensity)
    );
}

/// A tuning the debug bridge sets (a whole tuning, one tuning number, a
/// prime limit) is a change of the stated tuning, recorded at a new
/// revision. A temperament other than the stated state's is refused.
/// (`the_debug_bridge_tunings_give_the_components_records` holds the records
/// after each to the component's.)
#[cfg(feature = "jammer-debug-param-bridge")]
#[test]
fn the_debug_bridge_changes_the_stated_tuning_and_records_it() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
    assert_eq!(control.bridge_set_tuning_snapshot("tuning.snapshot", "syntonic", 705.0, 1200.0, 300.0, 2.0, 20.0, 10.0), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert_eq!(core.stated.state().definition.prime_limit, 11);
    assert_eq!(core.stated.state().revision, 2, "a change of tuning raises the revision");
    let state = control.performance.pop().expect("the change is recorded");
    assert_eq!(state.event.kind, melo_api::ExportEventKindDto::Snapshot);
    assert_eq!(state.tuning, Some(core.stated.state().tuning));
    assert_eq!(core.stated.state().tuning, melo_api::DtTuningDto { period_cents: 1200.0, generator_cents: 705.0, reference_tone_hz: 300.0, tone_diamond_x: 20.0, tone_diamond_y: 10.0 });
    for (id, value) in [("tuning.generator_cents", 690.0), ("tuning.tone_diamond.x", 40.0), ("tuning.tone_diamond.y", -30.0), ("tuning.reference_tone", 250.0), ("tuning.prime_limit", 1.0)] {
        let revision = core.stated.state().revision;
        assert_eq!(control.bridge_set_param_f32(id, value), BridgeStatus::Ok);
        core.render_frames(&control, &mut block);
        assert_eq!(core.stated.state().revision, revision + 1, "{id}");
    }
    assert_eq!(core.stated.state().definition.prime_limit, 7);
    assert_eq!(core.stated.state().tuning, melo_api::DtTuningDto { period_cents: 1200.0, generator_cents: 690.0, reference_tone_hz: 250.0, tone_diamond_x: 40.0, tone_diamond_y: -30.0 });
    // A Tone Diamond point outside the diamond is refused, and nothing changes.
    let before = core.stated.state().clone();
    assert_eq!(control.bridge_set_param_f32("tuning.tone_diamond.x", 1.0), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert_eq!(core.stated.state(), &before, "x = 1 with y = -30 is outside the diamond");
    // Another temperament is refused, and nothing changes.
    assert_eq!(control.bridge_set_tuning_snapshot("tuning.snapshot", "magic", 380.0, 1200.0, 300.0, 2.0, 0.0, 0.0), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert_eq!(core.stated.state(), &before);
}

/// The app's preparation checks the state, its prepared tuning choices and
/// the names of the Reference Pitch before it touches the running stream;
/// any refusal leaves everything as it was.
#[test]
fn a_preparation_is_checked_whole_before_the_stream_is_touched() {
    let (state, tunings) = prepared_states().remove(0);
    let names = |count: usize| {
        let identity = r#"{"initial":{"step":"D","alter":0,"octave":4},"displacement":{"nPer":0,"nGen":0}}"#;
        format!(r#"{{"initial":{identity},"presets":[{}]}}"#, vec![identity; count].join(","))
    };
    let candidate = prepare_candidate(test_library(), state.clone(), &tunings, &names(tunings.len())).unwrap();
    assert_eq!(candidate.actual, StatedTuning::prepared(test_library(), &state, &tunings).unwrap().state().clone());
    assert_eq!(candidate.reference_hz, candidate.actual.tuning.reference_tone_hz as f32);
    assert_eq!(candidate.prepared_names.len(), tunings.len());
    assert!(prepare_candidate(test_library(), state.clone(), &tunings, &names(1)).is_err(), "names that do not match the prepared bank");
    let conformance: melo_api::DtSnapshotDto = (&melo_api::realtime_export_conformance_snapshot(1, true).unwrap()).into();
    assert!(prepare_candidate(test_library(), conformance, &[], &names(0)).is_err());
}

/// The debug bridge's tuning changes on the engine give the records the
/// source that asked the component gave for the same change made the
/// former way. The former way raised no revision, so the revision is left
/// out of the comparison.
#[cfg(feature = "jammer-debug-param-bridge")]
#[test]
fn the_debug_bridge_tunings_give_the_components_records() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let mut source = ComponentSource::new(None, &[]);
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
    let compare_records = |core: &mut JammerAudioCore, source: &mut ComponentSource, what: &str| {
        let revision = core.stated.state().revision;
        let expression = core.stated_expression();
        source.engine.set_blue_axis(expression.blue_axis).unwrap();
        for (number, _, _) in reachable().into_iter().step_by(29) {
            let theirs = source.engine.realtime_note_on_2032(number, 0.5, 9, 9, revision).unwrap();
            assert_eq!(core.stated.note_start(number, 0.5, &expression, 9, 9), Some(theirs), "{what}: note {number}");
        }
        source.engine.all_off();
    };
    let snapshot = TuningSnapshot { temperament_idx: 5, generator_cents: 705.0, period_cents: 1200.0, reference_tone: 300.0, prime_limit: 2.0, tone_diamond_x: 20.0, tone_diamond_y: 10.0 };
    assert_eq!(control.bridge_set_tuning_snapshot("tuning.snapshot", "syntonic", 705.0, 1200.0, 300.0, 2.0, 20.0, 10.0), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert!(source.bridge_tuning_snapshot(snapshot));
    compare_records(&mut core, &mut source, "a whole tuning");
    for (id, value) in [("tuning.generator_cents", 690.0), ("tuning.tone_diamond.x", 40.0), ("tuning.tone_diamond.y", -30.0), ("tuning.reference_tone", 250.0), ("tuning.prime_limit", 1.0), ("expression_axis.arousal", 0.7)] {
        assert_eq!(control.bridge_set_param_f32(id, value), BridgeStatus::Ok);
        core.render_frames(&control, &mut block);
        assert!(source.bridge_param(id, value), "{id}");
        compare_records(&mut core, &mut source, id);
    }
    assert_eq!(core.stated_expression().arousal, 0.7, "an arousal the bridge sets is the arousal the records state");
}

/// The component takes a prime limit within one millionth of a whole number
/// as that number; the stated state takes only the exact code. Such a value
/// changes nothing, through a whole tuning or through the single parameter.
#[cfg(feature = "jammer-debug-param-bridge")]
#[test]
fn a_prime_limit_the_stated_state_refuses_changes_nothing() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
    let before = core.stated.state().clone();
    assert_eq!(control.bridge_set_tuning_snapshot("tuning.snapshot", "syntonic", 705.0, 1200.0, 300.0, 1.000_000_1, 0.0, 0.0), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert_eq!(core.stated.state(), &before);
    assert_eq!(control.bridge_set_param_f32("tuning.prime_limit", 1.000_000_1), BridgeStatus::Ok);
    core.render_frames(&control, &mut block);
    assert_eq!(core.stated.state(), &before);
    assert!(control.performance.pop().is_none(), "nothing was recorded");
}

