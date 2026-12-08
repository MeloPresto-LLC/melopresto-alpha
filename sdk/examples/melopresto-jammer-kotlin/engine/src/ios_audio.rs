// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Swift owns AVAudioSession and hosts the AUv3 that produces the instrument
//! sound. Its main actor owns the shared performance core and projects inputs
//! before scheduling the AU. RemoteIO only mixes the independent lesson click.
//! Neither audio callback waits for UI work or borrows the performance core.

use std::sync::atomic::{AtomicBool, Ordering};
use super::{stream_core, AudioSharedControl, HostedChannel, JammerAudioCore, NeutralMotionSample, DEFAULT_SAMPLE_RATE};
use crate::sound_library::JammerLibrary;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::Arc;

type AudioUnit = *mut c_void;
type AudioComponent = *mut c_void;
type OsStatus = i32;

const K_AUDIO_UNIT_TYPE_OUTPUT: u32 = u32::from_be_bytes(*b"auou");
const K_AUDIO_UNIT_SUBTYPE_REMOTE_IO: u32 = u32::from_be_bytes(*b"rioc");
const K_AUDIO_UNIT_MANUFACTURER_APPLE: u32 = u32::from_be_bytes(*b"appl");
const K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT: u32 = 8;
const K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK: u32 = 23;
const K_AUDIO_UNIT_SCOPE_INPUT: u32 = 1;
const K_AUDIO_UNIT_SCOPE_GLOBAL: u32 = 0;
const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1;
const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
const FRAMES_PER_RENDER: usize = 256;

#[repr(C)]
struct AudioComponentDescription {
    component_type: u32,
    component_subtype: u32,
    component_manufacturer: u32,
    component_flags: u32,
    component_flags_mask: u32,
}

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioTimeStamp {
    sample_time: f64,
    host_time: u64,
    rate_scalar: f64,
    word_clock_time: u64,
    smpte_time: [u32; 4],
    flags: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioBuffer {
    number_channels: u32,
    data_byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    number_buffers: u32,
    buffers: [AudioBuffer; 1],
}

type RenderProc = unsafe extern "C" fn(
    *mut c_void,
    *mut u32,
    *const AudioTimeStamp,
    u32,
    u32,
    *mut AudioBufferList,
) -> OsStatus;

#[repr(C)]
struct RenderCallback {
    input_proc: Option<RenderProc>,
    input_proc_ref_con: *mut c_void,
}

#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn AudioComponentFindNext(
        component: AudioComponent,
        description: *const AudioComponentDescription,
    ) -> AudioComponent;
    fn AudioComponentInstanceNew(component: AudioComponent, instance: *mut AudioUnit) -> OsStatus;
    fn AudioComponentInstanceDispose(instance: AudioUnit) -> OsStatus;
    fn AudioUnitSetProperty(
        instance: AudioUnit,
        property: u32,
        scope: u32,
        element: u32,
        data: *const c_void,
        size: u32,
    ) -> OsStatus;
    fn AudioUnitInitialize(instance: AudioUnit) -> OsStatus;
    fn AudioUnitUninitialize(instance: AudioUnit) -> OsStatus;
    fn AudioOutputUnitStart(instance: AudioUnit) -> OsStatus;
    fn AudioOutputUnitStop(instance: AudioUnit) -> OsStatus;
}

struct FactoryScoreReference {
    original: melo_api::DtSnapshotDto,
    aligned: melo_api::DtSnapshotDto,
}

struct CallbackState {
    click: super::LessonClick,
    muted: Arc<AtomicBool>,
    control: Arc<AudioSharedControl>,
}

impl CallbackState {
    fn mix(&mut self, output: &mut [(f32, f32)]) {
        if self.muted.load(Ordering::Acquire) {
            self.click.stop();
        } else {
            self.click.mix(&self.control.lesson_click, output);
        }
    }
}

/// A live iOS output. The audio callback takes no locks, waits for no other
/// thread and allocates no memory.
pub(crate) struct IosAudioOutput {
    unit: AudioUnit,
    state: Option<Box<CallbackState>>,
    core: Box<JammerAudioCore>,
    muted: Arc<AtomicBool>,
    control: Arc<AudioSharedControl>,
    library: JammerLibrary,
    prepared: Option<melo_api::DtSnapshotDto>,
    tuning_presets: Vec<melo_api::DtTuningDto>,
    score_reference: Option<FactoryScoreReference>,
    midi_port: Option<crate::midi_port::JammerMidiPort>,
    score: Option<super::score_sender::ScoreSender>,
    hosted_channel: HostedChannel,
    hosted_serial: Option<u64>,
    running: bool,
}

impl IosAudioOutput {
    pub(crate) fn open(library_json: &str) -> Result<Self, String> {
        let library = JammerLibrary::parse(library_json)?;
        let control = Arc::new(AudioSharedControl::new());
        let (core, start_name) = stream_core(DEFAULT_SAMPLE_RATE, &library, None, &[], &control)?;
        if let Some(reference_hz) = start_name {
            control.reference.restarted(reference_hz);
        }
        let hosted_channel = HostedChannel::new(Arc::clone(&control));
        let muted = Arc::new(AtomicBool::new(false));
        let mut state = Box::new(CallbackState {
            click: super::LessonClick::new(DEFAULT_SAMPLE_RATE),
            muted: Arc::clone(&muted),
            control: Arc::clone(&control),
        });
        let description = AudioComponentDescription {
            component_type: K_AUDIO_UNIT_TYPE_OUTPUT,
            component_subtype: K_AUDIO_UNIT_SUBTYPE_REMOTE_IO,
            component_manufacturer: K_AUDIO_UNIT_MANUFACTURER_APPLE,
            component_flags: 0,
            component_flags_mask: 0,
        };
        // SAFETY: the description is a valid RemoteIO component descriptor.
        let component = unsafe { AudioComponentFindNext(ptr::null_mut(), &description) };
        if component.is_null() {
            return Err("iOS RemoteIO audio component is unavailable".into());
        }
        let mut unit = ptr::null_mut();
        // SAFETY: Core Audio writes a newly created AudioUnit to `unit`.
        let status = unsafe { AudioComponentInstanceNew(component, &mut unit) };
        if status != 0 || unit.is_null() {
            return Err(format!("create RemoteIO AudioUnit failed ({status})"));
        }
        let callback = RenderCallback {
            input_proc: Some(render_callback),
            input_proc_ref_con: (&mut *state as *mut CallbackState).cast(),
        };
        let format = AudioStreamBasicDescription {
            sample_rate: f64::from(DEFAULT_SAMPLE_RATE),
            format_id: K_AUDIO_FORMAT_LINEAR_PCM,
            format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
            bytes_per_packet: 8,
            frames_per_packet: 1,
            bytes_per_frame: 8,
            channels_per_frame: 2,
            bits_per_channel: 32,
            reserved: 0,
        };
        let configure = unsafe {
            AudioUnitSetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&callback as *const RenderCallback).cast(),
                std::mem::size_of::<RenderCallback>() as u32,
            )
            .and_then_status(AudioUnitSetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&format as *const AudioStreamBasicDescription).cast(),
                std::mem::size_of::<AudioStreamBasicDescription>() as u32,
            ))
        };
        if configure != 0 {
            unsafe {
                AudioComponentInstanceDispose(unit);
            }
            return Err(format!("configure RemoteIO AudioUnit failed ({configure})"));
        }
        // SAFETY: all properties and the stable callback context are installed.
        let status = unsafe { AudioUnitInitialize(unit) };
        if status != 0 {
            unsafe {
                AudioComponentInstanceDispose(unit);
            }
            return Err(format!("initialize RemoteIO AudioUnit failed ({status})"));
        }
        Ok(Self {
            unit,
            state: Some(state),
            core: Box::new(core),
            muted,
            control,
            library,
            prepared: None,
            tuning_presets: Vec::new(),
            score_reference: None,
            midi_port: None,
            score: None,
            hosted_channel,
            hosted_serial: None,
            running: false,
        })
    }

    pub(crate) fn start(&mut self) -> Result<(), String> {
        if self.running {
            return Ok(());
        }
        self.control.hosted_audio.stream_started(DEFAULT_SAMPLE_RATE as u32);
        // SAFETY: this instance is initialized and not running.
        let status = unsafe { AudioOutputUnitStart(self.unit) };
        if status != 0 {
            return Err(format!("start RemoteIO AudioUnit failed ({status})"));
        }
        self.running = true;
        Ok(())
    }

    pub(crate) fn stop(&mut self) -> Result<(), String> {
        if !self.running {
            return Ok(());
        }
        // SAFETY: this instance is running.
        let status = unsafe { AudioOutputUnitStop(self.unit) };
        if status != 0 {
            return Err(format!("stop RemoteIO AudioUnit failed ({status})"));
        }
        self.running = false;
        self.control.stream_stopped();
        Ok(())
    }

    pub(crate) fn note_on(&self, note: u16, velocity: f32, captured_ns: u64) {
        self.control.enqueue_note_on_at(note, velocity, captured_ns);
    }

    pub(crate) fn note_off(&self, note: u16, captured_ns: u64) {
        self.control.enqueue_note_off_at(note, captured_ns);
    }

    pub(crate) fn all_off(&self) {
        self.control.request_all_off();
    }

    /// Stop output across changes to the shared reference. Both the local
    /// instrument and the network sender then receive the same prepared snapshot.
    fn update_score_reference(
        &mut self,
        change: impl FnOnce(&mut Self, melo_api::DtSnapshotDto) -> Result<(), String>,
    ) -> Result<(), String> {
        let running = self.running;
        self.stop()?;
        let live = self.core.stated.state().clone();
        let update = change(self, live);
        if running {
            self.start()?;
        }
        update
    }

    fn apply_factory_reference(
        &mut self,
        state: melo_api::DtSnapshotDto,
    ) -> Result<melo_api::DtSnapshotDto, String> {
        let name = crate::reference_identity::new_staff_reference_name()
            .ok_or("Kernel did not supply a new staff reference name")?;
        let identity = serde_json::json!({
            "initial": {
                "initial": serde_json::from_str::<serde_json::Value>(&name).map_err(|e| e.to_string())?,
                "displacement": { "nPer": 0, "nGen": 0 }
            },
            "presets": []
        });
        self.prepare_snapshot(state, Vec::new(), &identity.to_string())
    }

    fn prepare_factory_score_reference(&mut self) -> Result<(), String> {
        if self.prepared.is_some() {
            return Ok(());
        }
        self.update_score_reference(|output, live| {
            if let Some(target) =
                super::score_reference::aligned_factory_state(&output.library, &live)?
            {
                let aligned = output.apply_factory_reference(target)?;
                output.score_reference = Some(FactoryScoreReference {
                    original: live,
                    aligned,
                });
            }
            Ok(())
        })
    }

    fn restore_factory_score_reference(&mut self) -> Result<(), String> {
        if self.score_reference.is_none() {
            return Ok(());
        }
        self.update_score_reference(|output, live| {
            let Some(reference) = output.score_reference.as_ref() else {
                return Ok(());
            };
            // Preserve a new prepared bank, key change or tuning selected during the session.
            if output.prepared.as_ref() == Some(&reference.aligned)
                && live.revision == reference.aligned.revision
                && live.tuning == reference.aligned.tuning
            {
                output.apply_factory_reference(reference.original.clone())?;
                output.prepared = None;
            }
            output.score_reference = None;
            Ok(())
        })
    }

    fn prepare_snapshot(
        &mut self,
        snapshot: melo_api::DtSnapshotDto,
        tuning_presets: Vec<melo_api::DtTuningDto>,
        reference_names_json: &str,
    ) -> Result<melo_api::DtSnapshotDto, String> {
        let super::PreparedCandidate { actual, reference_hz, start_name, prepared_names } =
            super::prepare_candidate(&self.library, snapshot, &tuning_presets, reference_names_json)?;
        let was_running = self.running;
        if let Some(score) = &mut self.score {
            score.invalidate("A new performance state was prepared. Reconnect to Score.");
            self.score_reference = None;
        }
        self.stop()?;
        self.control.continuous.invalidate_stated();
        self.control.reference.prepared(start_name, prepared_names, reference_hz)?;
        self.control.queue.drain_discard();
        while self.control.performance.pop().is_some() {}
        self.control.atomic_all_off.store(false, std::sync::atomic::Ordering::Release);
        self.control.atomic_silence_now.store(false, std::sync::atomic::Ordering::Release);
        self.control.performance_fence_ns.store(0, std::sync::atomic::Ordering::Release);
        self.control.performance.overflow.store(false, std::sync::atomic::Ordering::Release);
        self.control.performance_revision.store(actual.revision, std::sync::atomic::Ordering::Release);
        self.control.forget_performance_tuning();
        let (core, _) = stream_core(DEFAULT_SAMPLE_RATE, &self.library, Some(&actual), &tuning_presets, &self.control)?;
        *self.core = core;
        self.muted.store(false, Ordering::Release);
        self.hosted_channel.prepared(&actual);
        if let Some(port) = &mut self.midi_port {
            port.prepare_performance(
                self.control.continuous.revision(),
                std::iter::from_fn(|| self.control.port_events.pop().map(|captured| captured.event)),
            );
        }
        self.prepared = Some(actual.clone());
        self.tuning_presets = tuning_presets;
        if was_running { self.start()?; }
        Ok(actual)
    }

    fn score_open(&mut self, address: String) -> Result<(), String> {
        self.score_close()?;
        if self.midi_port.is_some() {
            return Err("Close the MIDI destination before connecting to Score.".into());
        }
        let result = (|| {
            self.prepare_factory_score_reference()?;
            let state = match &self.prepared {
                Some(snapshot) => snapshot.clone(),
                None => crate::stated_tuning::StatedTuning::free_play(&self.library)?
                    .state()
                    .clone(),
            };
            self.score = Some(super::score_sender::ScoreSender::open(
                Arc::clone(&self.control),
                address,
                state,
            )?);
            Ok(())
        })();
        if result.is_err() {
            self.restore_factory_score_reference()?;
        }
        result
    }

    fn score_status(&mut self) -> String {
        if self.score_reference.is_some() && self.score.as_ref().is_some_and(|score| score.failed())
        {
            // Restoration is internal, not a new user preparation. Preserve the
            // original transport diagnosis until the user retries or disconnects.
            let failed = self.score.take();
            let restored = self.restore_factory_score_reference();
            self.score = failed;
            if let Err(error) = restored {
                return super::score_sender::error(error);
            }
        }
        self.score
            .as_ref()
            .map_or_else(super::score_sender::closed, |score| score.status())
    }

    fn score_close(&mut self) -> Result<(), String> {
        self.score.take();
        self.restore_factory_score_reference()
    }

    fn midi_port_open(
        &mut self,
        name: &str,
        version: &str,
        route: &str,
        transport: &str,
        profiles: &str,
        receiver: &str,
    ) -> Result<String, String> {
        if self.midi_port.is_some() || self.score.is_some() {
            return Err("a MIDI port is already open; close it before opening another".into());
        }
        let (port, description) = crate::midi_port::JammerMidiPort::open(
            name, version, route, transport, profiles, receiver,
        )?;
        while self.control.port_events.pop().is_some() {}
        self.control
            .port_events
            .overflow
            .store(false, std::sync::atomic::Ordering::Release);
        self.midi_port = Some(port);
        self.control
            .port_active
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(description.to_string())
    }

    fn midi_port_take(&mut self) -> String {
        match self.midi_port.as_mut() {
            Some(port) => super::midi_port_take_json(&self.control, port),
            None => "[]".to_string(),
        }
    }

    fn midi_port_close(&mut self) -> String {
        let Some(mut port) = self.midi_port.take() else {
            return "[]".to_string();
        };
        self.control.port_active.store(false, std::sync::atomic::Ordering::Release);
        let mut packets = port.take_preceding_packets();
        while let Some(captured) = self.control.port_events.pop() {
            packets.extend(port.packets_for(&captured.event));
        }
        packets.extend(port.release_all());
        crate::midi_port::packets_json(&packets).to_string()
    }

    fn auv3_open(
        &mut self,
        serial: u64,
        component_id: &str,
        component_version: u32,
        takes_midi_bytes: bool,
        takes_universal_midi_packets: bool,
        profiles_json: &str,
    ) -> Result<String, String> {
        if serial == 0 { return Err("hosted AUv3 serial must be nonzero".into()); }
        if self.hosted_serial.is_some() { return Err("a hosted instrument is already open; close it before opening another".into()); }
        let (synth, description) = crate::hosted_synth::JammerHostedSynth::open_auv3_stated(
            component_id,
            component_version,
            takes_midi_bytes,
            takes_universal_midi_packets,
            profiles_json,
            || {
                let tuning = crate::stated_tuning::default_sound_tuning(&self.library)?;
                melo_realtime_session::melo_support_unprepared_state(&tuning)
            },
        )?;
        self.hosted_channel.open(serial, synth);
        self.hosted_serial = Some(serial);
        Ok(description.to_string())
    }

    fn auv3_take(&self, serial: u64, words: &mut [i32]) -> usize {
        self.hosted_channel.take(serial, words)
    }

    fn auv3_release(&self, serial: u64) {
        self.hosted_channel.release(serial);
    }

    fn auv3_close(&mut self, serial: u64) -> u64 {
        let omitted = self.hosted_channel.close(serial);
        if self.hosted_serial == Some(serial) { self.hosted_serial = None; }
        omitted
    }
}

impl Drop for IosAudioOutput {
    fn drop(&mut self) {
        if self.running {
            unsafe {
                AudioOutputUnitStop(self.unit);
            }
        }
        unsafe {
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
        self.running = false;
        // Drop the callback context only after Core Audio can no longer call it.
        self.state.take();
    }
}

unsafe extern "C" fn render_callback(
    reference: *mut c_void,
    _flags: *mut u32,
    _time: *const AudioTimeStamp,
    _bus: u32,
    frames: u32,
    output: *mut AudioBufferList,
) -> OsStatus {
    if reference.is_null() || output.is_null() {
        return -50;
    }
    let state = &mut *reference.cast::<CallbackState>();
    let list = &mut *output;
    let frame_count = frames as usize;
    // Keep every failure path silent, including a route that negotiates an
    // unexpected buffer shape.
    for index in 0..list.number_buffers as usize {
        let buffer = &mut *list.buffers.as_mut_ptr().add(index);
        if !buffer.data.is_null() {
            ptr::write_bytes(buffer.data.cast::<u8>(), 0, buffer.data_byte_size as usize);
        }
    }
    if list.number_buffers == 1 {
        let buffer = &mut list.buffers[0];
        let available = (buffer.data_byte_size as usize) / 8;
        if buffer.data.is_null() || buffer.number_channels != 2 {
            return -50;
        }
        let count = frame_count.min(available);
        let samples = buffer.data.cast::<f32>();
        for offset in (0..count).step_by(FRAMES_PER_RENDER) {
            let chunk = (count - offset).min(FRAMES_PER_RENDER);
            let mut scratch = [(0.0f32, 0.0f32); FRAMES_PER_RENDER];
            state.mix(&mut scratch[..chunk]);
            for (index, (left, right)) in scratch[..chunk].iter().enumerate() {
                *samples.add((offset + index) * 2) = *left;
                *samples.add((offset + index) * 2 + 1) = *right;
            }
        }
        for sample in count * 2..(buffer.data_byte_size as usize / 4) {
            *samples.add(sample) = 0.0;
        }
        return 0;
    }
    if list.number_buffers == 2 {
        let buffers = list.buffers.as_mut_ptr();
        let left = &mut *buffers;
        let right = &mut *buffers.add(1);
        if left.data.is_null()
            || right.data.is_null()
            || left.number_channels != 1
            || right.number_channels != 1
        {
            return -50;
        }
        let count = frame_count.min((left.data_byte_size.min(right.data_byte_size) / 4) as usize);
        let left_samples = left.data.cast::<f32>();
        let right_samples = right.data.cast::<f32>();
        for offset in (0..count).step_by(FRAMES_PER_RENDER) {
            let chunk = (count - offset).min(FRAMES_PER_RENDER);
            let mut scratch = [(0.0f32, 0.0f32); FRAMES_PER_RENDER];
            state.mix(&mut scratch[..chunk]);
            for (index, (l, r)) in scratch[..chunk].iter().enumerate() {
                *left_samples.add(offset + index) = *l;
                *right_samples.add(offset + index) = *r;
            }
        }
        for index in count..(left.data_byte_size / 4) as usize {
            *left_samples.add(index) = 0.0;
        }
        for index in count..(right.data_byte_size / 4) as usize {
            *right_samples.add(index) = 0.0;
        }
        return 0;
    }
    -50
}

trait StatusChain {
    fn and_then_status(self, next: OsStatus) -> OsStatus;
}
impl StatusChain for OsStatus {
    fn and_then_status(self, next: OsStatus) -> OsStatus {
        if self == 0 {
            next
        } else {
            self
        }
    }
}

/// Creates an iOS Jammer audio output from the app's MeloPresto Sound library.
/// Returns null when parsing or AudioUnit setup fails. Swift must configure
/// and activate `AVAudioSession` before starting the output.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_create(library_json: *const c_char) -> *mut IosAudioOutput {
    if library_json.is_null() {
        return ptr::null_mut();
    }
    let text = match CStr::from_ptr(library_json).to_str() {
        Ok(text) => text,
        Err(_) => return ptr::null_mut(),
    };
    match IosAudioOutput::open(text) {
        Ok(output) => Box::into_raw(Box::new(output)),
        Err(_) => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_start(handle: *mut IosAudioOutput) -> i32 {
    handle
        .as_mut()
        .map_or(-1, |output| output.start().map_or(-1, |_| 0))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_stop(handle: *mut IosAudioOutput) -> i32 {
    handle
        .as_mut()
        .map_or(-1, |output| output.stop().map_or(-1, |_| 0))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_destroy(handle: *mut IosAudioOutput) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

/// Called on the same serial owner as input and packet reads. Run even when
/// no local instrument is selected so Score and external MIDI receive events.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_process_controls(handle: *mut IosAudioOutput) {
    if let Some(output) = handle.as_mut() {
        if output.running {
            output.core.process_controls(&output.control);
            output.muted.store(output.core.mute_until_note_on, Ordering::Release);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_note_on(
    handle: *mut IosAudioOutput,
    note: u16,
    velocity: f32,
    captured_ns: u64,
) {
    if let Some(output) = handle.as_ref() {
        output.note_on(note, velocity, captured_ns);
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_note_off(handle: *mut IosAudioOutput, note: u16, captured_ns: u64) {
    if let Some(output) = handle.as_ref() {
        output.note_off(note, captured_ns);
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_all_off(handle: *mut IosAudioOutput) {
    if let Some(output) = handle.as_ref() {
        output.all_off();
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_silence_now(handle: *const IosAudioOutput) {
    if let Some(output) = handle.as_ref() {
        output.control.invalidate_motion_sample();
        output.control.set_shift_active(false);
        output.control.request_silence_now();
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_shift_delta_from_do0(
    n_per: i32, n_gen: i32, delta_n_per: *mut i32, delta_n_gen: *mut i32,
) -> u8 {
    let (Some(out_per), Some(out_gen)) = (delta_n_per.as_mut(), delta_n_gen.as_mut()) else { return 0 };
    let Some((n_per, n_gen)) = super::shift_delta_from_do0(n_per, n_gen) else { return 0 };
    *out_per = n_per;
    *out_gen = n_gen;
    1
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_transpose_reference(
    handle: *const IosAudioOutput, delta_n_per: i32, delta_n_gen: i32, captured_ns: u64,
) -> u8 {
    let Some(output) = handle.as_ref() else { return 0 };
    if output.control.enqueue_reference_transpose_at(delta_n_per, delta_n_gen, captured_ns) { 1 }
    else { output.control.request_all_off(); 0 }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_select_tuning_preset(
    handle: *const IosAudioOutput, index: i32, captured_ns: u64,
) -> u8 {
    let Some(output) = handle.as_ref() else { return 0 };
    if index >= 0 && (index as usize) < output.tuning_presets.len() && captured_ns > 0 &&
        output.control.enqueue_tuning_preset_at(index, captured_ns) { 1 }
    else { output.control.request_all_off(); 0 }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_note_pitch_labels_json(
    handle: *const IosAudioOutput, flat_positions_json: *const c_char,
) -> *mut c_char {
    let result = (|| -> Result<String, String> {
        let output = handle.as_ref().ok_or("iOS audio output is unavailable")?;
        let notes = cstr_arg(flat_positions_json, "flat_positions_json")?;
        if notes.len() > 32768 { return Err("Lattice position list exceeds configuration limit".into()); }
        super::note_pitch_labels_json(&output.control, &notes)
    })();
    json_string(result.unwrap_or_else(error_json))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_prepare_snapshot_json(
    handle: *mut IosAudioOutput,
    snapshot_json: *const c_char,
    presets_json: *const c_char,
    reference_names_json: *const c_char,
) -> *mut c_char {
    let result = (|| -> Result<String, String> {
        let output = handle.as_mut().ok_or("iOS audio output is unavailable")?;
        let snapshot_text = cstr_arg(snapshot_json, "snapshot_json")?;
        let presets_text = cstr_arg(presets_json, "presets_json")?;
        let reference_names = cstr_arg(reference_names_json, "reference_names_json")?;
        if snapshot_text.len() > 32768 || presets_text.len() > 32768 || reference_names.len() > 32768 {
            return Err("Prepared tuning input exceeds configuration limit".into());
        }
        let snapshot = serde_json::from_str(&snapshot_text).map_err(|error| error.to_string())?;
        let presets = serde_json::from_str(&presets_text).map_err(|error| error.to_string())?;
        let actual = output.prepare_snapshot(snapshot, presets, &reference_names)?;
        serde_json::to_string(&actual).map_err(|error| error.to_string())
    })();
    json_string(result.unwrap_or_else(error_json))
}

/// The iOS Core Motion adapter submits a neutral quaternion exactly as the
/// Android sensor adapter does. Musical interpretation stays in the shared core.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_submit_motion_sample(
    handle: *const IosAudioOutput,
    timestamp_ns: i64,
    valid: u8,
    qw: f32,
    qx: f32,
    qy: f32,
    qz: f32,
    screen_quarter_turns: u8,
) {
    if let Some(output) = handle.as_ref() {
        output.control.submit_motion_sample(NeutralMotionSample::new(
            timestamp_ns, valid != 0, qw, qx, qy, qz, screen_quarter_turns,
        ));
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_set_shift_active(handle: *const IosAudioOutput, active: u8) {
    if let Some(output) = handle.as_ref() {
        output.control.set_shift_active(active != 0);
        if active != 0 {
            output.control.invalidate_motion_sample();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_blue_axis_consonance_cue(handle: *const IosAudioOutput) -> u8 {
    handle.as_ref().map_or(0, |output| u8::from(output.control.blue_axis_consonance_cue()))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_motion_expression_snapshot_json(handle: *const IosAudioOutput) -> *mut c_char {
    let controls = handle.as_ref()
        .map(|output| output.control.motion_expression_controls())
        .unwrap_or_else(super::MotionExpressionControls::neutral);
    json_string(serde_json::json!({
        "arousal": controls.arousal,
        "blue_axis": controls.blue_axis,
        "motion_vibrato_intensity": controls.motion_vibrato_intensity,
        "tremolo_intensity": controls.tremolo_intensity,
    }).to_string())
}

fn json_string(value: String) -> *mut c_char {
    CString::new(value).map_or(ptr::null_mut(), CString::into_raw)
}

fn error_json(error: impl std::fmt::Display) -> String {
    serde_json::json!({"error": error.to_string()}).to_string()
}

unsafe fn cstr_arg(value: *const c_char, name: &str) -> Result<String, String> {
    if value.is_null() {
        return Err(format!("{name} is null"));
    }
    CStr::from_ptr(value)
        .to_str()
        .map(str::to_owned)
        .map_err(|error| format!("{name} is not UTF-8 ({error})"))
}

/// Route options for a named MIDI destination and transport, using the same
/// receiver profiles and selector as Jammer on Android.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_midi_port_routes_json(
    name: *const c_char,
    version: *const c_char,
    route: *const c_char,
    transport: *const c_char,
    profiles: *const c_char,
) -> *mut c_char {
    let result = (|| {
        let name = cstr_arg(name, "name")?;
        let version = cstr_arg(version, "version")?;
        let route = cstr_arg(route, "route")?;
        let transport = cstr_arg(transport, "transport")?;
        let profiles = cstr_arg(profiles, "profiles")?;
        crate::midi_port::route_choices_json(&name, &version, &route, &transport, &profiles)
    })();
    json_string(result.unwrap_or_else(error_json))
}

/// Receiver choices for a MIDI port. Hosted plug-in profiles are filtered by
/// the shared session crate, so the app does not reproduce that policy.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_midi_port_options_json(
    profiles: *const c_char,
) -> *mut c_char {
    let result = (|| {
        let profiles_json = cstr_arg(profiles, "profiles")?;
        let profiles = melo_realtime_session::receiver_profiles_from_json(&profiles_json)?;
        let options: Vec<serde_json::Value> = melo_realtime_session::midi_port_receiver_choices(
            &profiles,
        )
        .into_iter()
        .map(|choice| serde_json::json!({"receiver": choice.receiver, "label": choice.label}))
        .collect();
        Ok::<_, String>(serde_json::Value::Array(options).to_string())
    })();
    json_string(result.unwrap_or_else(error_json))
}

/// Start a native Score connection on its own network thread.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_score_open_json(
    handle: *mut IosAudioOutput,
    address: *const c_char,
) -> *mut c_char {
    let result = (|| {
        let output = handle.as_mut().ok_or("iPhone audio is unavailable")?;
        output.score_open(cstr_arg(address, "Score address")?)?;
        Ok::<_, String>(output.score.as_ref().unwrap().status())
    })();
    json_string(result.unwrap_or_else(super::score_sender::error))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_score_status_json(
    handle: *mut IosAudioOutput,
) -> *mut c_char {
    json_string(
        handle
            .as_mut()
            .map_or_else(super::score_sender::closed, IosAudioOutput::score_status),
    )
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_score_close(handle: *mut IosAudioOutput) {
    if let Some(output) = handle.as_mut() {
        let _ = output.score_close();
    }
}

/// Opens a MIDI output through Rust's canonical route selector and encoder.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_midi_port_open_json(
    handle: *mut IosAudioOutput,
    name: *const c_char,
    version: *const c_char,
    route: *const c_char,
    transport: *const c_char,
    profiles: *const c_char,
    receiver: *const c_char,
) -> *mut c_char {
    let result = handle
        .as_mut()
        .ok_or_else(|| "audio handle is null".to_string())
        .and_then(|output| {
            let name = cstr_arg(name, "name")?;
            let version = cstr_arg(version, "version")?;
            let route = cstr_arg(route, "route")?;
            let transport = cstr_arg(transport, "transport")?;
            let profiles = cstr_arg(profiles, "profiles")?;
            let receiver = cstr_arg(receiver, "receiver")?;
            output.midi_port_open(&name, &version, &route, &transport, &profiles, &receiver)
        });
    json_string(result.unwrap_or_else(error_json))
}

/// Takes the MIDI packets produced since the previous call, in Rust order.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_midi_port_take_json(
    handle: *mut IosAudioOutput,
) -> *mut c_char {
    json_string(
        handle
            .as_mut()
            .map_or_else(|| "[]".to_string(), IosAudioOutput::midi_port_take),
    )
}

/// Closes the MIDI port and returns packets that release every held note.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_midi_port_close_json(
    handle: *mut IosAudioOutput,
) -> *mut c_char {
    json_string(
        handle
            .as_mut()
            .map_or_else(|| "[]".to_string(), IosAudioOutput::midi_port_close),
    )
}

/// Frees strings returned by `melo_ios_audio_*_json`.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_string_free(value: *mut c_char) {
    if !value.is_null() {
        drop(CString::from_raw(value));
    }
}

/// Selects and opens a hosted AUv3 component. Identity is the stable decimal
/// `type:subtype:manufacturer` tuple; version is Apple's numeric component
/// version. MIDI input support is what the host found on the instantiated unit.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_auv3_open_json(
    handle: *mut IosAudioOutput,
    serial: u64,
    component_id: *const c_char,
    component_version: u32,
    takes_midi_bytes: u8,
    takes_universal_midi_packets: u8,
    profiles: *const c_char,
) -> *mut c_char {
    let result = handle.as_mut().ok_or_else(|| "audio handle is null".to_string()).and_then(|output| {
        let component_id = cstr_arg(component_id, "component_id")?;
        let profiles = cstr_arg(profiles, "profiles")?;
        output.auv3_open(serial, &component_id, component_version, takes_midi_bytes != 0, takes_universal_midi_packets != 0, &profiles)
    });
    json_string(result.unwrap_or_else(error_json))
}

/// Writes the next ordered batch of UMP packet words to caller-owned memory.
/// Values use the Android hosted-synth framing: one header per packet followed
/// by its UMP words. The header low byte is the word count and bit 8 marks
/// `after_note_on`. Returns the number of `int32_t` values written.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_auv3_take(
    handle: *const IosAudioOutput,
    serial: u64,
    words: *mut i32,
    capacity: usize,
) -> usize {
    if capacity == 0 || capacity > 4096 || words.is_null() || !words.is_aligned() { return 0; }
    match handle.as_ref() {
        Some(output) => output.auv3_take(serial, std::slice::from_raw_parts_mut(words, capacity)),
        None => 0,
    }
}

/// Queues release packets for every note held by this hosted component. The
/// caller drains them with `melo_ios_audio_auv3_take` before close.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_auv3_release(handle: *const IosAudioOutput, serial: u64) {
    if let Some(output) = handle.as_ref() { output.auv3_release(serial); }
}

/// Closes the hosted component after its release packets have been drained;
/// returns how many note starts the selected receiver omitted.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_audio_auv3_close(handle: *mut IosAudioOutput, serial: u64) -> u64 {
    handle.as_mut().map_or(0, |output| output.auv3_close(serial))
}
