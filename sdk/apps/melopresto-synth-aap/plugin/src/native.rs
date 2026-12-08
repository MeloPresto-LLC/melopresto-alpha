// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Support on the plug-in's `midi2` port: each note's lattice
//! position, the stated tuning state and the expression, as MeloPresto's own
//! System Exclusive 8 (SysEx8) messages with MIDI 2.0 Note On and Note Off,
//! read by `melo_api::NativeMidi2Port::receive`.
//!
//! The receiving port, and the plug-in's synthesizer, are prepared from the
//! whole stated state, which the host sends once, ahead of the notes, on its
//! own SysEx8 stream (`melo_realtime_session::MELO_SUPPORT_STATE_STREAM`),
//! and again whenever it prepares another state. The audio thread assembles
//! that message's packets in a buffer of its own, made before processing;
//! a message whose start it did not see, or that does not fit, is never
//! assembled. A whole message is copied into one of two shared slots and
//! the instance's native worker thread is woken. The worker always takes
//! the newest whole state: a state handed over after it supersedes one not
//! yet taken. It makes and prepares a port, and then, holding the
//! instance's exclusion as any control call does, stops every note,
//! prepares the synthesizer from the same state (as MeloPresto Jammer
//! prepares its in-app synthesizer: temperament, prime limit and tuning,
//! with no note sounding) and installs the port in the decoder. Native
//! words that arrive after a whole state and before its port is installed
//! are kept, whole packets in order (`crate::kept::KeptWords`, at most
//! [`NATIVE_KEPT_WORDS`] words), and read once it is; if more arrive, the
//! rest are not kept, and after the kept words are read every note is
//! ended, so that no note whose end was not kept is left sounding. After
//! `prepare`, `receive` asks for no memory, so nothing here allocates on the
//! audio thread.
//!
//! The words of a run (the native words between two other packets, in
//! practice a block's) are read in one call to `receive`. The port refuses
//! a whole call when one message in it is refused (for example the end of
//! a note whose start never arrived); the run is then read again one
//! message at a time, so a refused message costs only itself.
//!
//! A note start becomes `SynthOp::LatticeNoteStart`: the plug-in sounds the
//! note at its lattice position under its own tuning state, through the same
//! call MeloPresto Jammer's in-app synthesizer makes, and bends it by the
//! Blue Axis it is sent; the frequency on the wire is not used. The note's
//! strength is read from its own MIDI 2.0 Note On (the 16-bit velocity the
//! sender wrote from the strength), because the receiver's event does not
//! carry it.

use melo_api::{DtSnapshotDto, NativeMidi2Port, NativeMidiEventDto};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use crate::kept::KeptWords;
use crate::wire::packet_words;

/// The device byte of the native SysEx8 header that both ends use on an AAP
/// plug-in's port.
pub const NATIVE_DEVICE: u8 = 0;
/// The UMP group: an AAP plug-in has one `midi2` port, group 0.
pub const NATIVE_GROUP: u8 = 0;
/// The per-note pitch bend range the sending port states (hundreds of
/// cents); the receiver reads each note's lattice position instead.
pub const NATIVE_PITCH_BEND_RANGE: u8 = 48;
/// Voices of MeloPresto Support notes: the wire slot in the low bits.
pub const NATIVE_VOICE_BASE: u32 = 0x4000_0000;
/// The bytes of native words read in one call (a block's event buffer is
/// 8 KiB by default; twice that).
pub const NATIVE_SEGMENT_BYTES: usize = 16 * 1024;
/// The bytes of the stated-state message the audio thread can hold.
pub const NATIVE_STATE_BYTES: usize = 64 * 1024;
/// The native words kept while a stated state is being prepared: about two
/// hundred note starts and ends.
pub const NATIVE_KEPT_WORDS: usize = 4096;

const FREE: u8 = 0;
const WRITING: u8 = 1;
const READY: u8 = 2;
const TAKEN: u8 = 3;

/// One whole stated-state message handed from the audio thread to the worker.
struct StateSlot {
    state: AtomicU8,
    generation: AtomicU64,
    len: AtomicUsize,
    bytes: UnsafeCell<Vec<u8>>,
}

impl StateSlot {
    fn new() -> Self {
        Self {
            state: AtomicU8::new(FREE),
            generation: AtomicU64::new(0),
            len: AtomicUsize::new(0),
            bytes: UnsafeCell::new(vec![0; NATIVE_STATE_BYTES]),
        }
    }
}

/// What the audio thread and the native worker share.
pub struct NativeShared {
    slots: [StateSlot; 2],
    worker: OnceLock<std::thread::Thread>,
    pub stop: AtomicBool,
    /// The newest state generation the worker refused.
    refused_generation: AtomicU64,
    /// The newest state generation the worker took.
    taken_generation: AtomicU64,
    /// State messages not assembled: cut short, headless, or too long.
    pub dropped_states: AtomicU64,
    /// Runs the receiving port refused whole, then read one message at a time.
    pub refused_blocks: AtomicU64,
    /// Messages the receiving port refused (each costs only itself).
    pub refused_messages: AtomicU64,
    /// Native words that arrived with no port and no state being prepared.
    pub words_before_ready: AtomicU64,
    /// Native words not kept while a state was being prepared.
    pub words_not_kept: AtomicU64,
    /// Native words dropped because no whole state is accepted: the newest
    /// was refused, or the words were kept for a state superseded or refused.
    pub words_without_a_state: AtomicU64,
    /// Stated states the worker refused.
    pub refused_states: AtomicU64,
    /// Stated states the worker prepared and installed.
    pub prepared_states: AtomicU64,
    /// Whole states the worker took up (prepared or refused).
    pub taken_states: AtomicU64,
    /// Faults a test armed on this instance (`plugin::test_faults`; the `test-hooks` feature only).
    #[cfg(feature = "test-hooks")]
    pub test_faults: std::sync::atomic::AtomicU8,
    /// Set when the worker caught a panic while it prepared a state: the instance is silent (every
    /// path, MeloPresto Support's and the MPE path) until the next whole state is installed.
    pub silenced: AtomicBool,
}

// SAFETY: a slot's `bytes` are written only while the slot is held as
// WRITING and read only while it is held as TAKEN; each state is taken by
// compare-and-swap, so a writer and a reader never meet in one slot. Only
// `publish` writes, and only the decoder of the one `process` that holds the
// instance's `in_flight` calls it (`plugin::Instance::render`), so two writers
// never race for the two slots either, whatever threads the host calls from.
unsafe impl Sync for NativeShared {}
unsafe impl Send for NativeShared {}

impl NativeShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            slots: [StateSlot::new(), StateSlot::new()],
            worker: OnceLock::new(),
            stop: AtomicBool::new(false),
            refused_generation: AtomicU64::new(0),
            taken_generation: AtomicU64::new(0),
            dropped_states: AtomicU64::new(0),
            refused_blocks: AtomicU64::new(0),
            refused_messages: AtomicU64::new(0),
            words_before_ready: AtomicU64::new(0),
            words_not_kept: AtomicU64::new(0),
            words_without_a_state: AtomicU64::new(0),
            refused_states: AtomicU64::new(0),
            prepared_states: AtomicU64::new(0),
            taken_states: AtomicU64::new(0),
            #[cfg(feature = "test-hooks")]
            test_faults: std::sync::atomic::AtomicU8::new(0),
            silenced: AtomicBool::new(false),
        })
    }

    /// The worker names its thread, so that a whole state wakes it.
    pub fn set_worker(&self, thread: std::thread::Thread) {
        let _ = self.worker.set(thread);
    }

    /// Wake the worker (to stop, or for a state).
    pub fn wake(&self) {
        if let Some(thread) = self.worker.get() {
            thread.unpark();
        }
    }

    /// Hand a whole state over (audio thread; allocation-free, lock-free).
    /// A state not yet taken is superseded.
    pub fn publish(&self, bytes: &[u8], generation: u64) {
        for (index, slot) in self.slots.iter().enumerate() {
            let held = slot
                .state
                .compare_exchange(FREE, WRITING, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
                || slot
                    .state
                    .compare_exchange(READY, WRITING, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok();
            if !held {
                continue;
            }
            // SAFETY: the slot is held as WRITING.
            let target = unsafe { &mut *slot.bytes.get() };
            target[..bytes.len()].copy_from_slice(bytes);
            slot.len.store(bytes.len(), Ordering::Release);
            slot.generation.store(generation, Ordering::Release);
            slot.state.store(READY, Ordering::Release);
            // An older state not yet taken is superseded.
            let other = &self.slots[1 - index];
            if other.generation.load(Ordering::Acquire) < generation {
                let _ =
                    other
                        .state
                        .compare_exchange(READY, FREE, Ordering::AcqRel, Ordering::Acquire);
            }
            self.wake();
            return;
        }
        // Both slots busy cannot happen: the worker holds at most one, and
        // only this thread writes.
        self.dropped_states.fetch_add(1, Ordering::Relaxed);
    }

    /// Take the newest whole state handed over, if any (worker).
    pub fn take_newest(&self) -> Option<(u64, Vec<u8>)> {
        self.take_newest_between(&mut |_| {})
    }

    /// [`Self::take_newest`], calling `between(0)` once the newest slot is
    /// held and `between(1)` after it is handed back, the points where the
    /// audio thread's hand-over may interleave (for the tests).
    pub fn take_newest_between(&self, between: &mut dyn FnMut(u8)) -> Option<(u64, Vec<u8>)> {
        loop {
            let newest = self
                .slots
                .iter()
                .filter(|slot| slot.state.load(Ordering::Acquire) == READY)
                .max_by_key(|slot| slot.generation.load(Ordering::Acquire))?;
            // Hold the slot first: only the audio thread changes a slot, and
            // never one the worker holds, so what is read now stands.
            if newest
                .state
                .compare_exchange(READY, TAKEN, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            let generation = newest.generation.load(Ordering::Acquire);
            between(0);
            let stale = generation <= self.taken_generation.load(Ordering::Acquire);
            // SAFETY: the slot is held as TAKEN.
            let bytes = (!stale).then(|| unsafe {
                (&*newest.bytes.get())[..newest.len.load(Ordering::Acquire)].to_vec()
            });
            // The worker never frees a slot it does not hold: an older state
            // is retracted by the audio thread when it hands a newer one
            // over, and one taken after a newer is passed over here.
            newest.state.store(FREE, Ordering::Release);
            between(1);
            if let Some(bytes) = bytes {
                self.taken_generation.store(generation, Ordering::Release);
                self.taken_states.fetch_add(1, Ordering::Relaxed);
                return Some((generation, bytes));
            }
        }
    }

    /// The state of one whole message, with a port prepared from it (worker).
    pub fn prepare(bytes: &[u8]) -> Result<(NativeMidi2Port, DtSnapshotDto), String> {
        let payloads = melo_api::MidiSysex8Decoder::default()
            .receive(bytes)
            .map_err(|e| e.to_string())?;
        let [payload] = payloads.as_slice() else {
            return Err(format!("{} stated states in one message", payloads.len()));
        };
        let snapshot = melo_realtime_session::read_melo_support_state(payload)?;
        let mut port = NativeMidi2Port::new(
            None,
            true,
            NATIVE_DEVICE,
            NATIVE_GROUP,
            NATIVE_PITCH_BEND_RANGE,
        )
        .map_err(|e| e.to_string())?;
        port.prepare(snapshot.clone()).map_err(|e| e.to_string())?;
        Ok((port, snapshot))
    }

    /// The worker could not prepare state `generation`.
    pub fn refused(&self, generation: u64) {
        self.refused_states.fetch_add(1, Ordering::Relaxed);
        self.refused_generation
            .fetch_max(generation, Ordering::AcqRel);
    }
}

/// The most Note On packets one run holds (each is two words).
const MAX_NOTE_ONS: usize = NATIVE_SEGMENT_BYTES / 8;

/// The audio thread's side of MeloPresto Support.
pub struct NativeLink {
    shared: Arc<NativeShared>,
    port: Option<Box<NativeMidi2Port>>,
    /// The generation of the installed port's state, and of the newest whole state handed over.
    installed: u64,
    completed: u64,
    segment: Vec<u8>,
    /// The strength of each Note On packet of the run, in order.
    note_on_strengths: Vec<f32>,
    events: Vec<NativeMidiEventDto>,
    /// The strength of each note-start event of the last `flush`.
    event_strengths: Vec<f32>,
    assembly: Vec<u8>,
    assembling: bool,
    kept: KeptWords,
    kept_cut: bool,
}

impl NativeLink {
    /// Allocates its buffers; call before processing.
    pub fn new(shared: Arc<NativeShared>) -> Self {
        Self {
            shared,
            port: None,
            installed: 0,
            completed: 0,
            segment: Vec::with_capacity(NATIVE_SEGMENT_BYTES),
            note_on_strengths: Vec::with_capacity(MAX_NOTE_ONS),
            events: vec![NativeMidiEventDto::NoteOff { voice: 0 }; NATIVE_SEGMENT_BYTES / 8],
            event_strengths: vec![1.0; NATIVE_SEGMENT_BYTES / 8],
            assembly: Vec::with_capacity(NATIVE_STATE_BYTES),
            assembling: false,
            kept: KeptWords::new(NATIVE_KEPT_WORDS),
            kept_cut: false,
        }
    }

    pub fn shared(&self) -> &Arc<NativeShared> {
        &self.shared
    }

    /// A port is prepared: native words are read.
    pub fn ready(&self) -> bool {
        self.port.is_some()
    }

    /// The installed port's stated state.
    pub fn state(&self) -> Option<&DtSnapshotDto> {
        self.port.as_ref().and_then(|port| port.snapshot())
    }

    /// Install the port prepared from state `generation` (off the audio
    /// thread, under the instance's exclusion); returns the port it
    /// replaces, to be dropped there too.
    pub fn install(
        &mut self,
        port: NativeMidi2Port,
        generation: u64,
    ) -> Option<Box<NativeMidi2Port>> {
        self.installed = generation;
        self.port.replace(Box::new(port))
    }

    /// Remove the installed port (off the audio thread, under the instance's exclusion), as after a
    /// panic that left it beside a synthesizer prepared from another state; returns it, to be
    /// dropped there too. Native words are then not read until the next whole state's port is
    /// installed.
    pub fn uninstall(&mut self) -> Option<Box<NativeMidi2Port>> {
        self.port.take()
    }

    /// A whole stated state was handed over and its port is not installed
    /// yet (nor refused): native words are kept until it is.
    pub fn awaiting(&self) -> bool {
        self.completed > self.installed
            && self.shared.refused_generation.load(Ordering::Acquire) < self.completed
    }

    /// A stated state was ever handed over: native words belong to MeloPresto
    /// Support, never to the MPE path, whatever becomes of the state.
    pub fn stated(&self) -> bool {
        self.completed > 0
    }

    /// The newest whole state was refused: no whole state is accepted for
    /// the words that follow it, which sound nothing until one is.
    pub fn rejecting(&self) -> bool {
        self.completed > 0
            && self.shared.refused_generation.load(Ordering::Acquire) >= self.completed
    }

    /// Drop a native packet that has no accepted state to be read under. Allocation-free.
    pub fn drop_without_state(&mut self, words: usize) {
        self.shared
            .words_without_a_state
            .fetch_add(words as u64, Ordering::Relaxed);
    }

    /// Drop the words kept for a state that was refused. Allocation-free.
    pub fn drop_kept_if_refused(&mut self) {
        if self.rejecting() && !self.kept.is_empty() {
            self.drop_without_state(self.kept.as_slice().len());
            self.kept.clear();
            self.kept_cut = false;
        }
    }

    /// Keep one native packet while a state is being prepared. Allocation-free.
    pub fn keep(&mut self, packet: &[u32]) {
        let lost = self.kept.keep(packet, false);
        if lost > 0 {
            self.kept_cut = true;
            self.shared
                .words_not_kept
                .fetch_add(lost as u64, Ordering::Relaxed);
        }
    }

    /// The words kept while the installed state was prepared, once it is
    /// installed: read them (with `append` and `flush`), then call
    /// `kept_read`. None while there are none to read.
    pub fn kept_to_read(&self) -> Option<&[u32]> {
        (!self.awaiting() && self.ready() && !self.kept.is_empty()).then(|| self.kept.as_slice())
    }

    /// The kept words were read; true when some were not kept, so that
    /// every note is to be ended.
    pub fn kept_read(&mut self) -> bool {
        self.kept.clear();
        std::mem::take(&mut self.kept_cut)
    }

    /// Copy one packet of the stated-state stream; hand the message over
    /// when it is whole. A message is assembled only from its own start to
    /// its own end. Allocation-free.
    pub fn stage_state_packet(&mut self, packet: &[u32]) {
        let status = (packet[0] >> 20) & 0xF;
        if status == 0 || status == 1 {
            if self.assembling {
                // A new start before the end: the earlier message was cut short.
                self.shared.dropped_states.fetch_add(1, Ordering::Relaxed);
            }
            self.assembly.clear();
            self.assembling = true;
        } else if !self.assembling {
            // The rest of a message whose start was not seen.
            return;
        }
        if self.assembly.len() + 4 * packet.len() > NATIVE_STATE_BYTES {
            self.assembling = false;
            self.shared.dropped_states.fetch_add(1, Ordering::Relaxed);
            return;
        }
        for word in packet {
            self.assembly.extend_from_slice(&word.to_be_bytes());
        }
        if status == 0 || status == 3 {
            self.assembling = false;
            if self.completed > self.installed && !self.kept.is_empty() {
                // Words kept for a state superseded before its port was installed.
                self.drop_without_state(self.kept.as_slice().len());
                self.kept.clear();
                self.kept_cut = false;
            }
            self.completed += 1;
            self.shared.publish(&self.assembly, self.completed);
        }
    }

    /// Add one native packet to the words read at the next `flush`.
    /// Returns false when the segment is full. Allocation-free.
    pub fn append(&mut self, packet: &[u32]) -> bool {
        if self.segment.len() + 4 * packet.len() > NATIVE_SEGMENT_BYTES {
            return false;
        }
        if is_note_on(packet) {
            self.note_on_strengths.push(note_on_strength(packet));
        }
        for word in packet {
            self.segment.extend_from_slice(&word.to_be_bytes());
        }
        true
    }

    pub fn has_words(&self) -> bool {
        !self.segment.is_empty()
    }

    /// Read the words appended since the last call: the number of events.
    /// When the port refuses the run, it is read again one message at a
    /// time and each refused message is counted. Allocation-free.
    pub fn flush(&mut self) -> usize {
        let Some(port) = self.port.as_mut() else {
            self.segment.clear();
            self.note_on_strengths.clear();
            return 0;
        };
        let count = match port.receive(&self.segment, &mut self.events) {
            Ok(n) => {
                let mut ons = self.note_on_strengths.iter();
                for k in 0..n {
                    if matches!(self.events[k], NativeMidiEventDto::NoteOn { .. }) {
                        self.event_strengths[k] = ons.next().copied().unwrap_or(1.0);
                    }
                }
                n
            }
            Err(_) => {
                self.shared.refused_blocks.fetch_add(1, Ordering::Relaxed);
                let mut count = 0;
                let mut ons = 0;
                let mut at = 0;
                while at < self.segment.len() {
                    let end = message_end(&self.segment, at);
                    let unit = &self.segment[at..end];
                    let first = u32::from_be_bytes([unit[0], unit[1], unit[2], unit[3]]);
                    let strength = (first >> 28 == 4 && (first >> 20) & 0xF == 0x9).then(|| {
                        let s = self.note_on_strengths.get(ons).copied().unwrap_or(1.0);
                        ons += 1;
                        s
                    });
                    match port.receive(unit, &mut self.events[count..]) {
                        Ok(n) => {
                            for k in count..count + n {
                                if matches!(self.events[k], NativeMidiEventDto::NoteOn { .. }) {
                                    self.event_strengths[k] = strength.unwrap_or(1.0);
                                }
                            }
                            count += n;
                        }
                        Err(_) => {
                            self.shared.refused_messages.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    at = end;
                }
                count
            }
        };
        self.segment.clear();
        self.note_on_strengths.clear();
        count
    }

    /// Event `k` of the last `flush`, and for a note start its strength.
    pub fn event(&self, k: usize) -> (NativeMidiEventDto, f32) {
        (self.events[k], self.event_strengths[k])
    }
}

fn is_note_on(packet: &[u32]) -> bool {
    packet[0] >> 28 == 4 && (packet[0] >> 20) & 0xF == 0x9
}

fn note_on_strength(packet: &[u32]) -> f32 {
    (packet[1] >> 16) as f32 / 65_535.0
}

/// The end (in bytes) of the message that starts at byte `at` of a run:
/// one MIDI 2.0 packet, or a whole SysEx8 message (its packets from its
/// start to its end).
fn message_end(segment: &[u8], at: usize) -> usize {
    let word = |at: usize| {
        u32::from_be_bytes([
            segment[at],
            segment[at + 1],
            segment[at + 2],
            segment[at + 3],
        ])
    };
    let first = word(at);
    let mut end = at + 4 * packet_words(first);
    if first >> 28 == 5 && (first >> 20) & 0xF == 1 {
        while end < segment.len() {
            let next = word(end);
            if next >> 28 != 5 || matches!((next >> 20) & 0xF, 0 | 1) {
                break;
            }
            end += 4 * packet_words(next);
            if (next >> 20) & 0xF == 3 {
                break;
            }
        }
    }
    end.min(segment.len())
}
