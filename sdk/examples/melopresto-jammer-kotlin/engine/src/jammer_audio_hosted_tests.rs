// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MeloPresto Jammer's engine playing through MeloPresto Support: what the
//! audio thread records for an open hosted synthesizer (the tuning it
//! sounds, each note, the motion values, a key change) reaches the
//! receiving end as the stated state and the events the Kernel's receiving
//! port reads, each note at its lattice position and its pitch without the
//! Blue Axis bend.

use super::*;
use crate::sound_library::test_library;

const MELOPRESTO_SYNTH: (&str, &str, &str, u64) = (
    "com.melopresto.jammer",
    "urn:org.melopresto/synth",
    "0.1.0",
    1,
);

fn melo_compatible_profile() -> String {
    r#"[{"schema_version": "melo-receiver-profile/v2", "profile_id": "melopresto-synth-in-jammer-test", "display_name": "MeloPresto Synth (test)",
        "profile_kind": "built_in", "category": "melo_compatible", "voice_allocation_policy": "omit_new_note",
        "basic_midi_policy": "polyphonic_quantized",
        "endpoint_match": {"stable_id_prefix": "com.melopresto.jammer/urn:org.melopresto/synth", "firmware_prefix": "0.1.0 (1)", "route_prefix": "aap"},
        "facts": [{"domain": "protocols", "key": "aap_midi_ump", "value": true},
                  {"domain": "protocols", "key": "midi2", "value": true},
                  {"domain": "microtuning", "key": "melo_native_midi2", "value": true}],
        "source_evidence": ["test"]}]"#
        .to_string()
}

fn stated() -> melo_api::DtSnapshotDto {
    let tuning = melo_api::DtTuningDto {
        period_cents: 1200.0,
        generator_cents: 696.578,
        reference_tone_hz: 293.664_767_917_407_6,
        tone_diamond_x: 50.0,
        tone_diamond_y: 40.0,
    };
    melo_api::syntonic_realtime_snapshot(tuning, 1, 11).unwrap()
}

/// The receiving end: the stated state from stream 1, then the events the
/// Kernel's receiving port reads from every other packet.
#[derive(Default)]
struct Receiver {
    port: Option<melo_api::NativeMidi2Port>,
    states: Vec<melo_api::DtSnapshotDto>,
}

impl Receiver {
    fn read(&mut self, slot: &mut HostedSynthSlot, control: &AudioSharedControl) -> Vec<melo_api::NativeMidiEventDto> {
        let mut events = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            events.extend(self.read_once(slot, control));
            if !slot.synth.as_ref().is_some_and(|s| s.has_pending_continuous()) { return events; }
            assert!(std::time::Instant::now() < deadline, "continuous state did not converge");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn read_once(
        &mut self,
        slot: &mut HostedSynthSlot,
        control: &AudioSharedControl,
    ) -> Vec<melo_api::NativeMidiEventDto> {
        let mut buffer = [0i32; 4096];
        let n = slot.take(control, 1, &mut buffer);
        let mut values = buffer[..n].iter().map(|v| *v as u32);
        let (mut state, mut native) = (Vec::new(), Vec::new());
        while let Some(heading) = values.next() {
            let words: Vec<u32> = (0..(heading & 0xFF))
                .map(|_| values.next().unwrap())
                .collect();
            let bytes = words.iter().flat_map(|w| w.to_be_bytes());
            if words[0] >> 28 == 5
                && (words[0] >> 8) & 0xFF
                    == u32::from(melo_realtime_session::MELO_SUPPORT_STATE_STREAM)
            {
                state.extend(bytes);
            } else {
                native.extend(bytes);
            }
        }
        for payload in melo_api::MidiSysex8Decoder::default()
            .receive(&state)
            .unwrap()
        {
            let snapshot = melo_realtime_session::read_melo_support_state(&payload).unwrap();
            let mut port = melo_api::NativeMidi2Port::new(None, true, 0, 0, 48).unwrap();
            port.prepare(snapshot.clone()).unwrap();
            self.port = Some(port);
            self.states.push(snapshot);
        }
        let mut events = vec![melo_api::NativeMidiEventDto::NoteOff { voice: 0 }; 64];
        let count = self
            .port
            .as_mut()
            .map_or(0, |port| port.receive(&native, &mut events).unwrap());
        events.truncate(count);
        events
    }
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

#[test]
fn the_engine_plays_a_held_blue_note_through_melopresto_support() {
    let control = AudioSharedControl::new();
    let mut core =
        JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated()))
            .unwrap();
    let p = MELOPRESTO_SYNTH;
    let (synth, description) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(
        p.0,
        p.1,
        p.2,
        p.3,
        true,
        &melo_compatible_profile(),
        || Ok(stated()),
    )
    .unwrap();
    assert_eq!(description["route"], "melopresto_support");
    let mut slot = HostedSynthSlot::default();
    slot.open(&control, 1, synth);
    let mut receiver = Receiver::default();
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];

    // The Kernel's sound-production component prepared from the same state: the oracle for the pitches.
    let mut component = melo_api::ModalEngine::from_library_text(crate::sound_library::test_library_text()).unwrap();
    component.set_instrument(crate::stated_tuning::DEFAULT_SOUND_NAME).unwrap();
    melo_api::prepare_modal_realtime_snapshot(&mut component, stated()).unwrap();

    // The first block states the tuning the engine states: the receiver is sent the whole state.
    core.render_frames(&control, &mut block);
    // Then the motion values the engine states, and no note.
    let first = receiver.read(&mut slot, &control);
    assert!(first.iter().all(|e| matches!(e, melo_api::NativeMidiEventDto::Expression { .. })), "{first:?}");
    assert_eq!(receiver.states.len(), 1);
    assert_eq!(receiver.states[0].definition, stated().definition);
    assert_eq!(receiver.states[0].tuning, core.stated.state().tuning);
    assert_eq!(receiver.states[0].tuning, component.realtime_tuning_snapshot().unwrap(), "which is the tuning the component holds");

    // A Blue Note (Me, at lattice position (3, -5)), held.
    let me = melo_api::dtf0_note_for_period_generator(3, -5).unwrap();
    control.enqueue_note_on_2032(me, 0.9);
    core.render_frames(&control, &mut block);
    assert!(
        block.iter().all(|frame| *frame == (0.0, 0.0)),
        "the engine makes no sound of its own"
    );
    let events = receiver.read(&mut slot, &control);
    let Some(melo_api::NativeMidiEventDto::NoteOn {
        n_per,
        n_gen,
        frequency_hz,
        ..
    }) = events.last().copied()
    else {
        panic!("{events:?}")
    };
    assert_eq!((n_per, n_gen), (3, -5));
    let unbent = component.note_frequency(3, -5).unwrap();
    assert!(
        cents(unbent, frequency_hz).abs() < 0.01,
        "the pitch on the wire carries no bend: {frequency_hz} Hz, {unbent} Hz"
    );

    // The jammist rolls the phone: the Blue Axis to its top while the note is held.
    let rolled = MotionExpressionControls {
        blue_axis: 1.0,
        ..core.motion_controls
    };
    core.apply_motion_controls(&control, rolled);
    core.publish_continuous(&control);
    let events = receiver.read(&mut slot, &control);
    let [melo_api::NativeMidiEventDto::Expression { expression, .. }] = events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(expression.blue_axis, 1.0);

    // A key change: the Reference Pitch up one generator; the held note follows.
    let before = core.stated.state().tuning;
    assert!(control.queue.push_at(
        AudioCmd::ReferenceTranspose {
            delta_nPer: 0,
            delta_nGen: 1
        },
        0
    ));
    core.render_frames(&control, &mut block);
    let events = receiver.read(&mut slot, &control);
    let tuning = events
        .iter()
        .find_map(|event| match event {
            melo_api::NativeMidiEventDto::Tuning { tuning, .. } => Some(*tuning),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{events:?}"));
    let moved = cents(before.reference_tone_hz, tuning.reference_tone_hz);
    println!("key change of one generator on the wire: {moved} cents");
    assert!((moved - before.generator_cents).abs() < 0.01);
    assert_eq!(tuning, core.stated.state().tuning);
    component.transpose_reference_by_lattice_interval(0, 1).unwrap();
    assert_eq!(tuning, component.realtime_tuning_snapshot().unwrap(), "the component given the same key change holds the same tuning");

    // The release.
    control.enqueue_note_off_2032(me);
    core.render_frames(&control, &mut block);
    let events = receiver.read(&mut slot, &control);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, melo_api::NativeMidiEventDto::NoteOff { .. })),
        "{events:?}"
    );
}

// --- what real playing can hold ---------------------------------------------------------

fn open_melopresto_synth(control: &AudioSharedControl, slot: &mut HostedSynthSlot) {
    let p = MELOPRESTO_SYNTH;
    let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(
        p.0,
        p.1,
        p.2,
        p.3,
        true,
        &melo_compatible_profile(),
        || Ok(stated()),
    )
    .unwrap();
    slot.open(control, 1, synth);
}

fn note_on_events(events: &[melo_api::NativeMidiEventDto]) -> usize {
    events.iter().filter(|e| matches!(e, melo_api::NativeMidiEventDto::NoteOn { .. })).count()
}

/// A note the jammist plays in the first block after MeloPresto Synth is
/// chosen is sent, after the stated state.
#[test]
fn a_note_in_the_first_block_after_opening_is_sent() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    open_melopresto_synth(&control, &mut slot);
    control.enqueue_note_on_2032(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut receiver = Receiver::default();
    let events = receiver.read(&mut slot, &control);
    assert_eq!(receiver.states.len(), 1);
    assert_eq!(note_on_events(&events), 1, "{events:?}");
    assert_eq!(slot.synth.as_ref().unwrap().omitted_notes(), 0);
}

/// The motion values are never queued with the notes: for a synthesizer
/// sent by either adapter only the latest is offered to its scheduler.
#[test]
fn motion_values_never_fill_the_note_ring() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    // MeloPresto Support's path: the motion values are published for it.
    let mut slot = HostedSynthSlot::default();
    open_melopresto_synth(&control, &mut slot);
    while control.hosted_events.pop().is_some() {}
    for step in 0..400 {
        let moved = MotionExpressionControls { blue_axis: (step % 100) as f32 / 100.0, ..core.motion_controls };
        core.apply_motion_controls(&control, moved);
        core.publish_continuous(&control);
    }
    assert!(control.hosted_events.pop().is_none(), "no motion value is queued with the notes");
    assert!(!control.hosted_events.overflow.load(Ordering::Acquire));
    assert!(control.hosted_continuous_changed.load(Ordering::Acquire), "they are published, the latest only");
}

/// When the ring of note events was full, every note the hosted
/// synthesizer holds is ended: a Note Off is never the event that is lost.
#[test]
fn a_full_note_ring_ends_every_held_note() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    open_melopresto_synth(&control, &mut slot);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut receiver = Receiver::default();
    receiver.read(&mut slot, &control);
    let me = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
    control.enqueue_note_on_2032(me, 0.9);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    // The hosted thread falls behind: the ring fills and the note's end is refused.
    let filler = melo_api::ExportEventDto { sequence: 0, kind: melo_api::ExportEventKindDto::Expression, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: 0 };
    while control.hosted_events.push(filler, 0) {}
    control.enqueue_note_off_2032(me);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut ends = 0;
    for _ in 0..4 {
        ends += receiver.read(&mut slot, &control).iter().filter(|e| matches!(e, melo_api::NativeMidiEventDto::NoteOff { .. })).count();
    }
    assert_eq!(ends, 1, "the held note is ended");
    assert_eq!(control.hosted_held_notes_ended.load(Ordering::Acquire), 1, "counted once, for the chooser's notice");
}

/// Events recorded before another stated state was prepared go to the old
/// state; the new state is sent whole with the tuning the engine sounds
/// after it.
#[test]
fn events_from_before_a_new_state_are_never_read_against_it() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    open_melopresto_synth(&control, &mut slot);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut receiver = Receiver::default();
    receiver.read(&mut slot, &control);
    // A key change recorded, not yet taken, when the app prepares a song's state.
    assert!(control.queue.push_at(AudioCmd::ReferenceTranspose { delta_nPer: 0, delta_nGen: 1 }, 0));
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let song = melo_api::syntonic_realtime_snapshot(melo_api::DtTuningDto { generator_cents: 697.0, ..stated().tuning }, 9, 7).unwrap();
    let mut song_core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&song)).unwrap();
    slot.prepared(&control, &song);
    // The key change reaches the old state, before the new one.
    let old = receiver.read(&mut slot, &control);
    assert!(old.iter().any(|e| matches!(e, melo_api::NativeMidiEventDto::Tuning { .. })), "{old:?}");
    assert_eq!(receiver.states.len(), 1);
    song_core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    receiver.read(&mut slot, &control);
    let last = receiver.states.last().unwrap();
    assert_eq!(last.definition, song.definition);
    assert_eq!(last.tuning, song_core.stated.state().tuning, "the song's own tuning");
}

/// The debug bridge's tuning change reaches a hosted synthesizer in the
/// block that applies it, in order with that block's notes, as a key change
/// does; not at the start of the next block.
#[cfg(feature = "jammer-debug-param-bridge")]
#[test]
fn the_debug_bridges_tuning_change_is_stated_in_the_block_that_applies_it() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    control.hosted_active.store(true, Ordering::Release);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    while control.hosted_events.pop().is_some() {}
    let re = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
    control.enqueue_note_on_2032(re, 0.9);
    control.bridge_set_tuning_snapshot("tuning.snapshot", "syntonic", 697.0, 1200.0, 300.0, 2.0, 0.0, 0.0);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let kinds: Vec<_> = std::iter::from_fn(|| control.hosted_events.pop())
        .map(|captured| (captured.event.kind, captured.tuning.is_some()))
        .collect();
    assert_eq!(
        kinds,
        [(melo_api::ExportEventKindDto::NoteStart, false), (melo_api::ExportEventKindDto::Snapshot, true)],
        "the note, then the tuning the engine applies after it in the same block"
    );
}

fn native_channel() -> (std::sync::Arc<AudioSharedControl>, HostedChannel) {
    let control = std::sync::Arc::new(AudioSharedControl::new());
    let channel = HostedChannel::new(std::sync::Arc::clone(&control));
    let p = MELOPRESTO_SYNTH;
    let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(
        p.0,
        p.1,
        p.2,
        p.3,
        true,
        &melo_compatible_profile(),
        || Ok(stated()),
    )
    .unwrap();
    channel.open(7, synth);
    (control, channel)
}

/// Through MeloPresto Support's channel, a take with nothing waiting (no
/// note event, no words left, no full ring, no new motion values) takes no
/// lock, as for every hosted synthesizer.
#[test]
fn a_melopresto_support_take_with_nothing_waiting_takes_no_lock() {
    let (control, channel) = native_channel();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut words = [0i32; 4096];
    while channel.take(7, &mut words) > 0 {}
    // The same motion values again change nothing.
    core.apply_motion_controls(&control, core.motion_controls);
    let channel = std::sync::Arc::new(channel);
    let held = std::sync::Arc::clone(&channel);
    let (locked, unlock) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let holder = std::thread::spawn(move || {
        let _slot = held.slot();
        locked.0.send(()).unwrap();
        unlock.1.recv().unwrap();
    });
    locked.1.recv().unwrap();
    let began = std::time::Instant::now();
    assert_eq!(channel.take(7, &mut words), 0);
    assert!(began.elapsed() < std::time::Duration::from_millis(50), "returned while another thread holds the slot");
    unlock.0.send(()).unwrap();
    holder.join().unwrap();
}

/// A full ring of note events reaches the synthesizer through the channel:
/// its held notes are ended and the count the chooser reads goes up, even
/// when the ring was emptied before the take.
#[test]
fn a_full_ring_is_seen_through_the_channel() {
    let (control, channel) = native_channel();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut words = [0i32; 4096];
    while channel.take(7, &mut words) > 0 {}
    control.enqueue_note_on_2032(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    while channel.take(7, &mut words) > 0 {}
    control.hosted_events.overflow.store(true, Ordering::Release);
    assert!(channel.take(7, &mut words) > 0, "the Note Off of the held note");
    assert_eq!(control.hosted_held_notes_ended.load(Ordering::Acquire), 1);
}

/// Projected synthesizers see the same current controls as native synthesizers;
/// their output adapters decide which ones the receiver can represent.
#[test]
fn motion_values_are_published_for_projected_receivers_too() {
    let control = std::sync::Arc::new(AudioSharedControl::new());
    let channel = HostedChannel::new(std::sync::Arc::clone(&control));
    let profile = include_str!("../../../../realtime-export/profiles/dexed-aap-0-9.json");
    let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap(
        "org.androidaudioplugin.ports.juce.dexed",
        "juceaap:44657864",
        "1.0.0",
        130,
        true,
        &format!("[{profile}]"),
    )
    .unwrap();
    channel.open(3, synth);
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let moved = MotionExpressionControls { blue_axis: 0.9, ..core.motion_controls };
    core.apply_motion_controls(&control, moved);
    core.publish_continuous(&control);
    assert!(control.hosted_continuous_changed.load(Ordering::Acquire));
}


fn take_all(channel: &HostedChannel, serial: u64, receiver: &mut ChannelReceiver) -> Vec<melo_api::NativeMidiEventDto> {
    let mut events = Vec::new();
    let mut words = [0i32; 512];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        let n = channel.take(serial, &mut words);
        if n == 0 {
            let pending = channel.slot().synth.as_ref().is_some_and(|s| s.has_pending_continuous());
            if !pending { return events; }
            assert!(std::time::Instant::now() < deadline, "continuous state did not converge");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        events.extend(receiver.read_values(&words[..n]));
    }
}

/// The receiving end for words taken through a channel, in the app's buffer of 512 values.
#[derive(Default)]
struct ChannelReceiver {
    port: Option<melo_api::NativeMidi2Port>,
    states: Vec<melo_api::DtSnapshotDto>,
    state_bytes: Vec<u8>,
    decoder: melo_api::MidiSysex8Decoder,
}

impl ChannelReceiver {
    fn read_values(&mut self, values: &[i32]) -> Vec<melo_api::NativeMidiEventDto> {
        let mut values = values.iter().map(|v| *v as u32);
        let mut native = Vec::new();
        let mut out = Vec::new();
        while let Some(heading) = values.next() {
            let words: Vec<u32> = (0..(heading & 0xFF)).map(|_| values.next().unwrap()).collect();
            let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
            if words[0] >> 28 == 5 && (words[0] >> 8) & 0xFF == u32::from(melo_realtime_session::MELO_SUPPORT_STATE_STREAM) {
                for payload in self.decoder.receive(&bytes).unwrap() {
                    let snapshot = melo_realtime_session::read_melo_support_state(&payload).unwrap();
                    let mut port = melo_api::NativeMidi2Port::new(None, true, 0, 0, 48).unwrap();
                    port.prepare(snapshot.clone()).unwrap();
                    self.port = Some(port);
                    self.states.push(snapshot);
                }
            } else if let Some(port) = self.port.as_mut() {
                native.extend(bytes);
                let mut events = vec![melo_api::NativeMidiEventDto::NoteOff { voice: 0 }; 64];
                let count = port.receive(&native, &mut events).unwrap();
                out.extend_from_slice(&events[..count]);
                native.clear();
            }
        }
        out
    }
}

/// A key change lost because the ring of note events was full is stated at
/// the next callback: the held notes end, and the plug-in is sent the new tuning.
#[test]
fn a_key_change_lost_to_a_full_ring_is_stated_again() {
    let (control, channel) = native_channel();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut receiver = ChannelReceiver::default();
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    take_all(&channel, 7, &mut receiver);
    let filler = melo_api::ExportEventDto { sequence: 0, kind: melo_api::ExportEventKindDto::Expression, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: 0 };
    while control.hosted_events.push(filler, 0) {}
    assert!(control.queue.push_at(AudioCmd::ReferenceTranspose { delta_nPer: 0, delta_nGen: 1 }, 0));
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let mut events = take_all(&channel, 7, &mut receiver);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    events.extend(take_all(&channel, 7, &mut receiver));
    let tuning = events.iter().find_map(|e| match e {
        melo_api::NativeMidiEventDto::Tuning { tuning, .. } => Some(*tuning),
        _ => None,
    });
    assert_eq!(tuning, Some(core.stated.state().tuning), "the new tuning: {events:?}");
}

/// A tuning statement the ring could not take is tried again at the next callback.
#[test]
fn a_tuning_statement_the_ring_refused_is_tried_again() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let filler = melo_api::ExportEventDto { sequence: 0, kind: melo_api::ExportEventKindDto::Expression, voice_token: None, lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: 0 };
    while control.hosted_events.push(filler, 0) {}
    control.hosted_wants_tuning.store(true, Ordering::Release);
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    while control.hosted_events.pop().is_some() {}
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let captured = control.hosted_events.pop().expect("the tuning, stated again");
    assert!(captured.tuning.is_some());
}

/// A full ring left by an earlier opening ends nothing in a new one and says nothing.
#[test]
fn a_new_opening_starts_with_no_full_ring() {
    let control = std::sync::Arc::new(AudioSharedControl::new());
    let channel = HostedChannel::new(std::sync::Arc::clone(&control));
    control.hosted_events.overflow.store(true, Ordering::Release);
    let p = MELOPRESTO_SYNTH;
    let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(p.0, p.1, p.2, p.3, true, &melo_compatible_profile(), || Ok(stated())).unwrap();
    channel.open(9, synth);
    let mut words = [0i32; 512];
    while channel.take(9, &mut words) > 0 {}
    assert_eq!(control.hosted_held_notes_ended.load(Ordering::Acquire), 0);
}

/// The app takes before the first callback: the motion values are still
/// sent once the state is stated, though they never change.
#[test]
fn a_take_before_the_first_callback_loses_no_motion_values() {
    let (control, channel) = native_channel();
    let mut receiver = ChannelReceiver::default();
    assert!(take_all(&channel, 7, &mut receiver).is_empty(), "nothing stated yet");
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
    let events = take_all(&channel, 7, &mut receiver);
    assert_eq!(receiver.states.len(), 1);
    assert!(events.iter().any(|e| matches!(e, melo_api::NativeMidiEventDto::Expression { .. })), "{events:?}");
}

/// After a release or a close, a moving phone hands nothing more over.
#[test]
fn a_released_synthesizer_is_sent_no_motion_values() {
    for close in [false, true] {
        let (control, channel) = native_channel();
        let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
        core.render_frames(&control, &mut vec![(0.0, 0.0); BLOCK_SIZE]);
        let mut words = [0i32; 512];
        while channel.take(7, &mut words) > 0 {}
        if close {
            channel.close(7);
        } else {
            channel.release(7);
        }
        let moved = MotionExpressionControls { blue_axis: 0.7, ..core.motion_controls };
        core.apply_motion_controls(&control, moved);
        core.publish_continuous(&control);
        assert!(!control.hosted_continuous_changed.load(Ordering::Acquire), "close {close}");
    }
}

// Coherence under concurrent publication is exercised by
// continuous_state::tests::concurrent_reads_never_mix_revisions, including
// tuning, expression and all held voice slots in the same transaction.

fn profile_stating(voice_count: Option<u32>) -> String {
    let count = voice_count.map_or(String::new(), |count| format!(r#""voice_count": {count},"#));
    melo_compatible_profile().replace(r#""basic_midi_policy""#, &format!(r#"{count} "basic_midi_policy""#))
}

/// Notes of the 2032 table at note-classes, between 60 Hz and 2 kHz in the
/// prepared tuning (period 1200 cents, generator 696.578 cents, Re0 at
/// 293.66 Hz): every one starts, in the engine and at a receiver.
fn notes_in_the_singing_range(_core: &JammerAudioCore) -> Vec<u16> {
    (-8..=8i16)
        .flat_map(|n_per| (-8..=8i16).map(move |n_gen| (n_per, n_gen)))
        .filter(|(n_per, n_gen)| {
            let hz = 293.664_767_917_407_6 * 2f64.powf((f64::from(*n_per) * 1200.0 + f64::from(*n_gen) * 696.578) / 1200.0);
            (60.0..2000.0).contains(&hz)
        })
        .filter_map(|(n_per, n_gen)| melo_api::dtf0_note_for_period_generator(n_per, n_gen))
        .collect()
}

/// How many notes are held when the engine first ends one to make room,
/// with the chosen receiver opened from `profile` (none: no hosted
/// synthesizer); None when sixty-four notes are held and none was ended.
fn notes_held_before_the_oldest_is_ended(profile: Option<String>) -> Option<usize> {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    if let Some(profile) = profile {
        let p = MELOPRESTO_SYNTH;
        let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(p.0, p.1, p.2, p.3, true, &profile, || Ok(stated())).unwrap();
        slot.open(&control, 1, synth);
    }
    let notes = notes_in_the_singing_range(&core);
    assert!(notes.len() > 65, "{} notes to hold", notes.len());
    let mut started = 0;
    for note in notes {
        control.enqueue_note_on_2032(note, 0.7);
        core.drain_commands(&control);
        while let Some(event) = control.performance.pop() {
            match event.event.kind {
                melo_api::ExportEventKindDto::NoteEnd => return Some(started),
                melo_api::ExportEventKindDto::NoteStart => started += 1,
                _ => {}
            }
        }
        if started == 64 {
            return None;
        }
    }
    panic!("{started} notes started, fewer than sixty-four, and none was ended");
}

/// The limit at which the engine ends its oldest held note is the open
/// synthesizer's own: the count its receiver profile states. With no hosted
/// synthesizer open, and with one whose profile states no count, the engine
/// applies no limit (MeloPresto Jammer makes no synthesizer's sound itself,
/// so it has no count of its own).
#[test]
fn the_oldest_note_is_ended_at_the_chosen_receivers_voice_count() {
    assert_eq!(notes_held_before_the_oldest_is_ended(None), None);
    assert_eq!(notes_held_before_the_oldest_is_ended(Some(profile_stating(None))), None);
    assert_eq!(notes_held_before_the_oldest_is_ended(Some(profile_stating(Some(32)))), Some(32));
    assert_eq!(notes_held_before_the_oldest_is_ended(Some(profile_stating(Some(16)))), Some(16));
    assert_eq!(notes_held_before_the_oldest_is_ended(Some(profile_stating(Some(8)))), Some(8));
}

/// A voice count left by a closed synthesizer is not applied to the next.
/// One control throughout, as in the app: a synthesizer whose profile states
/// sixteen voices is opened and limits the notes; it is released, and with
/// none open no note is ended by a limit; a synthesizer whose profile states
/// no count is opened, and no note is ended by a limit either; and one that
/// states sixteen limits again.
#[test]
fn a_voice_count_left_by_a_closed_synthesizer_is_not_applied_to_the_next() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
    let notes = notes_in_the_singing_range(&core);
    let p = MELOPRESTO_SYNTH;
    let open = |slot: &mut HostedSynthSlot, serial, voices: Option<u32>| {
        let (synth, _) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(p.0, p.1, p.2, p.3, true, &profile_stating(voices), || Ok(stated())).unwrap();
        slot.open(&control, serial, synth);
    };
    // Holds `count` notes from nothing held, and returns how many note ends the engine recorded for them.
    let ends_while_holding = |core: &mut JammerAudioCore, slot: &mut HostedSynthSlot, open_serial: Option<u64>, count: usize| {
        let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
        control.request_all_off();
        core.render_frames(&control, &mut block);
        while control.performance.pop().is_some() {}
        let (mut starts, mut ends) = (0, 0);
        for note in notes.iter().take(count) {
            control.enqueue_note_on_2032(*note, 0.7);
            core.render_frames(&control, &mut block);
            while let Some(event) = control.performance.pop() {
                match event.event.kind {
                    melo_api::ExportEventKindDto::NoteStart => starts += 1,
                    melo_api::ExportEventKindDto::NoteEnd => ends += 1,
                    _ => {}
                }
            }
            // What is recorded for the open synthesizer is taken, as its thread takes it.
            if let Some(serial) = open_serial {
                let mut words = [0i32; 4096];
                while slot.take(&control, serial, &mut words) > 0 {}
            }
        }
        assert_eq!(starts, count, "every note starts");
        ends
    };

    open(&mut slot, 1, Some(16));
    assert_eq!(control.hosted_voices.load(Ordering::Acquire), 16);
    assert_eq!(ends_while_holding(&mut core, &mut slot, Some(1), 20), 4, "sixteen voices stated: each note past the sixteenth ends the oldest");

    // Released: with no synthesizer open no count applies, though the closed one's is still what was last stored.
    slot.release(&control, 1);
    core.render_frames(&control, &mut block);
    assert!(!control.hosted_active.load(Ordering::Acquire));
    assert_eq!(ends_while_holding(&mut core, &mut slot, None, 20), 0, "no synthesizer open: no note is ended by a limit");

    // The next synthesizer states no count: the sixteen of the one before it is not applied to it.
    open(&mut slot, 2, None);
    assert!(control.hosted_active.load(Ordering::Acquire));
    assert_eq!(control.hosted_voices.load(Ordering::Acquire), 0, "the opening stores its own statement, which is none");
    assert_eq!(ends_while_holding(&mut core, &mut slot, Some(2), 20), 0, "a synthesizer that states no count: no note is ended by a limit");

    // And a synthesizer that states a count again is limited by its own.
    slot.release(&control, 2);
    core.render_frames(&control, &mut block);
    open(&mut slot, 3, Some(8));
    assert_eq!(ends_while_holding(&mut core, &mut slot, Some(3), 20), 12, "eight voices stated");
}

/// Thirty-two notes held through MeloPresto Support reach the receiving end
/// as thirty-two note starts and no note end; the thirty-third is preceded
/// by the end of the first.
#[test]
fn thirty_two_notes_reach_a_receiver_that_states_thirty_two_voices() {
    let control = AudioSharedControl::new();
    let mut core = JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&stated())).unwrap();
    let p = MELOPRESTO_SYNTH;
    let (synth, _) =
        crate::hosted_synth::JammerHostedSynth::open_aap_stated(p.0, p.1, p.2, p.3, true, &profile_stating(Some(32)), || Ok(stated())).unwrap();
    let mut slot = HostedSynthSlot::default();
    slot.open(&control, 1, synth);
    let mut receiver = Receiver::default();
    let mut block = vec![(0.0, 0.0); BLOCK_SIZE];
    core.render_frames(&control, &mut block);
    receiver.read(&mut slot, &control);
    let notes: Vec<u16> = notes_in_the_singing_range(&core).into_iter().take(33).collect();
    assert_eq!(notes.len(), 33);
    let (mut starts, mut ends) = (Vec::new(), Vec::new());
    for (index, note) in notes.iter().enumerate() {
        control.enqueue_note_on_2032(*note, 0.7);
        core.render_frames(&control, &mut block);
        let before = starts.len();
        for event in receiver.read(&mut slot, &control) {
            match event {
                melo_api::NativeMidiEventDto::NoteOn { voice, .. } => starts.push(voice),
                melo_api::NativeMidiEventDto::NoteOff { voice } => ends.push((index, voice)),
                _ => {}
            }
        }
        assert_eq!(starts.len(), before + 1, "note {index} (number {note}) reaches the receiving end");
        if index == 31 {
            assert_eq!((starts.len(), ends.len()), (32, 0), "thirty-two notes are held");
        }
    }
    assert_eq!(starts.len(), 33);
    assert_eq!(ends, [(32, starts[0])], "the thirty-third note ends the first, and only it");
}
