// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The AAP event buffer's Universal MIDI Packet (UMP) words, translated into
//! MeloPresto Synth operations ([`SynthOp`]). This is a transport decoder:
//! it states each note's exact frequency from the key number and the pitch
//! carrier the sender used, and holds no musical decision (`NAM-001`: the
//! key number is transport only, never a pitch identity).
//!
//! Carriers followed (each is measured on the device by the conformance
//! tool, `sdk/conformance/realtime-export/android-aap/`):
//! - MIDI 1.0 notes in UMP (message type 2);
//! - MPE (MIDI Polyphonic Expression: one note per channel with its own
//!   pitch bend), as MIDI 1.0 or MIDI 2.0 channel voice messages, with the
//!   MPE Configuration Message (which sets each member channel's bend range
//!   to 4800 cents) and the bend range stated per channel by RPN 0
//!   (Registered Parameter Number 0), a bend before or after its note-on;
//! - MIDI 2.0 note-on with the Pitch 7.9 attribute, per-note pitch bend
//!   (4800 cents when no range is stated) and registered per-note
//!   controller 3 (Pitch 7.25);
//! - AAP parameter changes as SysEx8 (8-bit System Exclusive) messages,
//!   in the form `aap/ext/midi.h` states (`aapMidi2ParameterSysex8`);
//! - JR Timestamps (Jitter Reduction Timestamps, in units of 1/31250
//!   second), which move the sample offset of the words after them.
//!
//! A held note's pitch is its base pitch (the key's standard pitch, the
//! note-on's Pitch 7.9 attribute, or a later Pitch 7.25 controller) with
//! the channel's bend and the note's own per-note bend on top, as the MIDI
//! 2.0 channel voice model states them; each retune is stated against the
//! pitch the note started at. Channel-mode messages (all sound off, all
//! notes off) act on the channel they arrive on. A note end is never
//! dropped. Every other packet is skipped and counted. Decoding does not
//! allocate.

use crate::native::{NativeLink, NATIVE_VOICE_BASE};
use melo_api::NativeMidiEventDto;
use melo_synth_bridge::melo_synth::registry::{PARAM_AROUSAL, PARAM_BLUE_AXIS};
use melo_synth_bridge::melo_synth::{SynthOp, TimedOp};

/// The most operations other than note ends one block can carry; more are
/// dropped and counted.
pub const MAX_OPS_PER_BLOCK: usize = 1024;
/// The most notes held at once; one more ends the oldest.
pub const MAX_HELD: usize = 64;
/// The capacity the caller gives one block's operation list: the capped
/// operations, plus a note end for every note held at the block's start (by
/// MIDI and by MeloPresto Support, up to [`MAX_HELD`] each) and for every note
/// started in it, so that no note end of a held note is ever dropped. A note
/// end for a note that is not held is not an operation at all.
pub const OPS_CAPACITY: usize = 2 * MAX_OPS_PER_BLOCK + 2 * MAX_HELD;
/// The bend range of a channel when nothing states one (MIDI 1.0's 200 cents).
const DEFAULT_RANGE_CENTS: f64 = 200.0;
/// The bend range the MPE Configuration Message gives each member channel.
const MPE_MEMBER_RANGE_CENTS: f64 = 4800.0;
/// The per-note pitch bend range when none is stated (MIDI 2.0: 4800 cents).
const PER_NOTE_RANGE_CENTS: f64 = 4800.0;
/// JR Timestamp ticks per second.
const JR_TICKS_PER_SECOND: f64 = 31_250.0;

/// One parameter the AAP metadata lists, by its AAP index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AapParam {
    /// A registry parameter of MeloPresto Synth: id, plain minimum, maximum
    /// and the number of steps (0 for a continuous value).
    Registry {
        id: u32,
        min: f64,
        max: f64,
        steps: i32,
    },
    /// The motion vibrato intensity, 0 to 1.
    MotionVibrato,
    /// The tremolo intensity, 0 to 1.
    Tremolo,
}

#[derive(Debug, Clone, Copy)]
struct Channel {
    range_cents: f64,
    /// The channel's bend as a fraction of its range, -1 to 1.
    bend: f64,
    /// The selected registered parameter, (0x7F, 0x7F) for none.
    rpn: (u8, u8),
    /// A non-registered parameter is selected; Data Entry is not for an RPN.
    nrpn: bool,
    data_msb: u8,
}

impl Channel {
    fn bend_cents(&self) -> f64 {
        self.bend * self.range_cents
    }
}

const CHANNEL: Channel = Channel {
    range_cents: DEFAULT_RANGE_CENTS,
    bend: 0.0,
    rpn: (0x7F, 0x7F),
    nrpn: false,
    data_msb: 0,
};

#[derive(Debug, Clone, Copy)]
struct Held {
    voice: u32,
    /// group << 11 | channel << 7 | key
    place: u16,
    /// The note's base pitch, in cents above key 0's standard pitch.
    base_cents: f64,
    /// The note's sounding pitch at its start.
    start_cents: f64,
    per_note_bend_cents: f64,
    last_offset: f64,
    age: u64,
}

const NO_HELD: Held = Held {
    voice: u32::MAX,
    place: u16::MAX,
    base_cents: 0.0,
    start_cents: 0.0,
    per_note_bend_cents: 0.0,
    last_offset: 0.0,
    age: 0,
};

/// What one block's decoding met.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DecodeInfo {
    pub packets: u32,
    pub skipped: u32,
    pub dropped: u32,
}

/// The decoder for one plug-in instance.
pub struct UmpDecoder {
    sample_rate: f64,
    params: Vec<AapParam>,
    channels: [Channel; 256],
    /// Per group: the member channels of the lower zone (master channel 0)
    /// and of the upper zone (master channel 15), set by the MPE
    /// Configuration Message; 0 when that zone is not configured.
    zones: [(u32, u32); 16],
    held: [Held; MAX_HELD],
    next_voice: u32,
    age: u64,
    /// MeloPresto Support, when the instance reads it.
    native: Option<NativeLink>,
    /// The voices MeloPresto Support started that have not ended (oldest
    /// first; one more than [`MAX_HELD`] forgets the oldest): a note end is
    /// read only for one of them.
    native_held: [u32; MAX_HELD],
    native_held_len: usize,
}

/// One block's output: the list, its cap, and the sample offset of the
/// packet being decoded.
struct Out<'a> {
    list: &'a mut Vec<TimedOp>,
    offset: u32,
    capped: usize,
    info: DecodeInfo,
}

impl Out<'_> {
    /// Room for one more operation that is not a note end.
    fn has_room(&self) -> bool {
        self.capped < MAX_OPS_PER_BLOCK && self.list.len() < self.list.capacity()
    }

    /// Adds `op`; false when it was dropped (the cap, or a list given less
    /// than [`OPS_CAPACITY`]).
    fn push(&mut self, op: SynthOp) -> bool {
        let end = matches!(op, SynthOp::NoteEnd { .. });
        if !end && self.capped >= MAX_OPS_PER_BLOCK {
            self.info.dropped += 1;
            return false;
        }
        if self.list.len() >= self.list.capacity() {
            // Only a caller that gave less than OPS_CAPACITY reaches this.
            self.info.dropped += 1;
            return false;
        }
        if !end {
            self.capped += 1;
        }
        self.list.push(TimedOp {
            sample_offset: self.offset,
            op,
        });
        true
    }
}

/// The standard frequency of key number `key` raised by `cents`: the
/// transport decoding every MIDI carrier shares (key 69 is 440 Hz, a key
/// step is 100 cents).
pub fn key_cents_to_hz(cents_above_key_0: f64) -> f64 {
    440.0 * ((cents_above_key_0 - 6_900.0) / 1_200.0).exp2()
}

fn place(group: u32, channel: u32, key: u32) -> u16 {
    ((group << 11) | (channel << 7) | key) as u16
}

impl UmpDecoder {
    pub fn new(sample_rate: f64, params: Vec<AapParam>) -> Self {
        Self {
            sample_rate,
            params,
            channels: [CHANNEL; 256],
            zones: [(0, 0); 16],
            held: [NO_HELD; MAX_HELD],
            next_voice: 1,
            age: 0,
            native: None,
            native_held: [0; MAX_HELD],
            native_held_len: 0,
        }
    }

    /// Read MeloPresto Support through `link` (see [`crate::native`]).
    pub fn with_native(mut self, link: NativeLink) -> Self {
        self.native = Some(link);
        self
    }

    pub fn native(&self) -> Option<&NativeLink> {
        self.native.as_ref()
    }

    pub fn native_mut(&mut self) -> Option<&mut NativeLink> {
        self.native.as_mut()
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
    }

    /// Forget every held note and channel setting (prepare, deactivate).
    pub fn clear(&mut self) {
        self.channels = [CHANNEL; 256];
        self.zones = [(0, 0); 16];
        self.held = [NO_HELD; MAX_HELD];
        self.native_held_len = 0;
    }

    /// A note MeloPresto Support started is held. Allocation-free.
    fn native_hold(&mut self, voice: u32) {
        if self.native_held[..self.native_held_len].contains(&voice) {
            return;
        }
        if self.native_held_len == MAX_HELD {
            self.native_held.copy_within(1.., 0);
            self.native_held_len -= 1;
        }
        self.native_held[self.native_held_len] = voice;
        self.native_held_len += 1;
    }

    /// The note MeloPresto Support ends was held: true, and it is not any more.
    fn native_release(&mut self, voice: u32) -> bool {
        let Some(at) = self.native_held[..self.native_held_len].iter().position(|v| *v == voice) else {
            return false;
        };
        self.native_held.copy_within(at + 1..self.native_held_len, at);
        self.native_held_len -= 1;
        true
    }

    /// Decode `words` (one block's event buffer after its header) for a
    /// block of `frames` frames into `out`, which is cleared first. Give
    /// `out` a capacity of [`OPS_CAPACITY`]; it never grows.
    pub fn decode(&mut self, words: &[u32], frames: u32, out: &mut Vec<TimedOp>) -> DecodeInfo {
        out.clear();
        let mut o = Out {
            list: out,
            offset: 0,
            capped: 0,
            info: DecodeInfo::default(),
        };
        self.read_kept_native(&mut o);
        let mut offset_frames = 0.0f64;
        let last = frames.saturating_sub(1);
        let mut i = 0;
        while i < words.len() {
            let w0 = words[i];
            let size = packet_words(w0);
            if i + size > words.len() {
                o.info.skipped += 1;
                break;
            }
            let packet = &words[i..i + size];
            i += size;
            o.info.packets += 1;
            o.offset = (offset_frames as u32).min(last);
            let native_word = self.native.as_ref().is_some_and(|n| n.ready() || n.awaiting() || n.stated())
                && match w0 >> 28 {
                    0x4 => true,
                    0x5 => !is_aap_parameter(packet) && sysex8_stream(w0) != melo_realtime_session::MELO_SUPPORT_STATE_STREAM,
                    _ => false,
                };
            if native_word {
                let native = self.native.as_mut().expect("ready or awaiting");
                if native.rejecting() {
                    // No whole state is accepted: sound nothing, never the key's standard pitch.
                    native.drop_without_state(packet.len());
                    continue;
                }
                if native.awaiting() {
                    // A stated state is being prepared: kept, and read once it is.
                    native.keep(packet);
                    continue;
                }
                if !native.append(packet) {
                    self.flush_native(&mut o);
                    let _ = self.native.as_mut().expect("ready").append(packet);
                }
                continue;
            }
            // Every other packet ends a run of native words, which are read
            // at the sample offset where they arrived.
            self.flush_native(&mut o);
            o.offset = (offset_frames as u32).min(last);
            let followed = match w0 >> 28 {
                0x0 if (w0 >> 20) & 0xF == 0x2 => {
                    offset_frames +=
                        f64::from(w0 & 0xFFFF) / JR_TICKS_PER_SECOND * self.sample_rate;
                    true
                }
                0x2 => self.midi1(w0, &mut o),
                0x4 => self.midi2(w0, packet[1], &mut o),
                0x5 if sysex8_stream(w0) == melo_realtime_session::MELO_SUPPORT_STATE_STREAM
                    && !is_aap_parameter(packet)
                    && self.native.is_some() =>
                {
                    self.native.as_mut().expect("checked").stage_state_packet(packet);
                    true
                }
                0x5 => self.parameter(packet, &mut o),
                _ => false,
            };
            if !followed {
                o.info.skipped += 1;
            }
        }
        self.flush_native(&mut o);
        o.info
    }

    /// Read the native words kept while the installed state was being
    /// prepared, at the start of the block; if some were not kept, end every
    /// note after them. Allocation-free.
    fn read_kept_native(&mut self, o: &mut Out) {
        if let Some(native) = self.native.as_mut() {
            native.drop_kept_if_refused();
        }
        let mut at = 0;
        loop {
            let Some(native) = self.native.as_mut() else { return };
            let Some(words) = native.kept_to_read() else { return };
            if at >= words.len() {
                break;
            }
            let size = packet_words(words[at]).min(words.len() - at);
            let mut packet = [0u32; 4];
            packet[..size].copy_from_slice(&words[at..at + size]);
            at += size;
            if !native.append(&packet[..size]) {
                self.flush_native(o);
                let _ = self.native.as_mut().expect("present").append(&packet[..size]);
            }
        }
        self.flush_native(o);
        if self.native.as_mut().is_some_and(NativeLink::kept_read) {
            o.push(SynthOp::AllNotesOff);
        }
    }

    /// Read the native words appended since the last call and turn each
    /// event into operations. Allocation-free.
    fn flush_native(&mut self, o: &mut Out) {
        let Some(native) = self.native.as_mut() else { return };
        if !native.has_words() {
            return;
        }
        let count = native.flush();
        for k in 0..count {
            let (event, strength) = self.native.as_ref().expect("present").event(k);
            match event {
                NativeMidiEventDto::NoteOn { voice, n_per, n_gen, .. } => {
                    let voice = NATIVE_VOICE_BASE | u32::from(voice);
                    if o.push(SynthOp::LatticeNoteStart { voice, n_per, n_gen, strength }) {
                        self.native_hold(voice);
                    }
                }
                NativeMidiEventDto::NoteOff { voice } => {
                    // A note end for a note that is not held costs nothing and takes no place.
                    let voice = NATIVE_VOICE_BASE | u32::from(voice);
                    if self.native_release(voice) {
                        o.push(SynthOp::NoteEnd { voice });
                    }
                }
                NativeMidiEventDto::Tuning { tuning, .. } => {
                    o.push(SynthOp::Tuning(tuning));
                }
                NativeMidiEventDto::Expression { expression, .. } => {
                    o.push(SynthOp::Param { id: PARAM_AROUSAL, plain: f64::from(expression.arousal) });
                    o.push(SynthOp::Param { id: PARAM_BLUE_AXIS, plain: f64::from(expression.blue_axis) });
                    o.push(SynthOp::MotionVibrato(expression.motion_vibrato_intensity));
                    o.push(SynthOp::Tremolo(expression.tremolo_intensity));
                }
            }
        }
    }

    fn channel(&self, group: u32, channel: u32) -> &Channel {
        &self.channels[((group << 4) | channel) as usize]
    }

    fn channel_mut(&mut self, group: u32, channel: u32) -> &mut Channel {
        &mut self.channels[((group << 4) | channel) as usize]
    }

    fn note_on(
        &mut self,
        group: u32,
        channel: u32,
        key: u32,
        base_cents: f64,
        strength: f32,
        o: &mut Out,
    ) {
        let at = place(group, channel, key);
        // A note-on for a place still held ends that note first.
        self.note_off(at, o);
        if !o.has_room() {
            o.info.dropped += 1;
            return;
        }
        let slot = match self.held.iter().position(|h| h.voice == u32::MAX) {
            Some(slot) => slot,
            None => {
                // Every slot is held: the oldest note ends.
                let mut oldest = 0;
                for (i, h) in self.held.iter().enumerate() {
                    if h.age < self.held[oldest].age {
                        oldest = i;
                    }
                }
                o.push(SynthOp::NoteEnd {
                    voice: self.held[oldest].voice,
                });
                oldest
            }
        };
        let voice = self.next_voice;
        self.next_voice = if self.next_voice >= NATIVE_VOICE_BASE - 1 {
            1
        } else {
            self.next_voice + 1
        };
        self.age += 1;
        let start_cents = base_cents + self.bend_on(group, channel);
        self.held[slot] = Held {
            voice,
            place: at,
            base_cents,
            start_cents,
            age: self.age,
            ..NO_HELD
        };
        o.push(SynthOp::NoteStart {
            voice,
            frequency_hz: key_cents_to_hz(start_cents),
            strength,
        });
    }

    fn note_off(&mut self, at: u16, o: &mut Out) {
        for h in self.held.iter_mut() {
            if h.place == at && h.voice != u32::MAX {
                o.push(SynthOp::NoteEnd { voice: h.voice });
                *h = NO_HELD;
            }
        }
    }

    /// The master channel of the MPE zone `channel` is a member of.
    fn master_of(&self, group: u32, channel: u32) -> Option<u32> {
        let (lower, upper) = self.zones[group as usize];
        if lower > 0 && (1..=lower).contains(&channel) {
            Some(0)
        } else if upper > 0 && (15 - upper..15).contains(&channel) {
            Some(15)
        } else {
            None
        }
    }

    /// The channels a message on `channel` reaches: a zone's master channel
    /// reaches the whole zone, every other channel itself. As a range of
    /// channels, `first..end`, and the master itself.
    fn reach(&self, group: u32, channel: u32) -> (u32, u32, Option<u32>) {
        let (lower, upper) = self.zones[group as usize];
        match channel {
            0 if lower > 0 => (1, lower + 1, Some(0)),
            15 if upper > 0 => (15 - upper, 15, Some(15)),
            _ => (channel, channel + 1, None),
        }
    }

    /// The bend a note on `channel` sounds with: its channel's bend, and the
    /// zone's master-channel bend on top for a member channel.
    fn bend_on(&self, group: u32, channel: u32) -> f64 {
        let own = self.channel(group, channel).bend_cents();
        match self.master_of(group, channel) {
            Some(master) => own + self.channel(group, master).bend_cents(),
            None => own,
        }
    }

    fn reached(&self, group: u32, at_channel: u32, channel: u32) -> bool {
        let (first, end, master) = self.reach(group, channel);
        (first..end).contains(&at_channel) || master == Some(at_channel)
    }

    /// End every held note a channel-mode message on `channel` reaches (all
    /// notes off; all sound off): the channel's own, or the whole zone's on
    /// a zone's master channel.
    fn channel_off(&mut self, group: u32, channel: u32, o: &mut Out) {
        for i in 0..MAX_HELD {
            let h = self.held[i];
            let (g, c) = (u32::from(h.place >> 11), u32::from((h.place >> 7) & 0xF));
            if h.voice != u32::MAX && g == group && self.reached(group, c, channel) {
                o.push(SynthOp::NoteEnd { voice: h.voice });
                self.held[i] = NO_HELD;
            }
        }
    }

    /// Restate the pitch offset of every held note a bend on `channel`
    /// reaches: the channel's own, or the whole zone's on a zone's master
    /// channel.
    ///
    /// From the MPE specification (MIDI Polyphonic Expression, as I know it;
    /// its text was not read here): a pitch bend on a zone's master channel
    /// applies to every note of the zone and adds to each member channel's
    /// own bend, and channel-wide messages on the master channel (all notes
    /// off, all sound off) apply to the whole zone. A master channel's bend
    /// range stays its own (200 cents unless stated), as the Configuration
    /// Message sets only the member channels to 4800.
    fn retune_channel(&mut self, group: u32, channel: u32, o: &mut Out) {
        for i in 0..MAX_HELD {
            let h = self.held[i];
            let (g, c) = (u32::from(h.place >> 11), u32::from((h.place >> 7) & 0xF));
            if h.voice == u32::MAX || g != group || !self.reached(group, c, channel) {
                continue;
            }
            let offset =
                h.base_cents + self.bend_on(group, c) + h.per_note_bend_cents - h.start_cents;
            if offset != h.last_offset {
                self.held[i].last_offset = offset;
                o.push(SynthOp::NotePitchOffset {
                    voice: h.voice,
                    cents: offset as f32,
                });
            }
        }
    }

    fn controller(&mut self, group: u32, channel: u32, controller: u8, value: u8, o: &mut Out) {
        match controller {
            101 => {
                let c = self.channel_mut(group, channel);
                c.rpn.0 = value;
                c.nrpn = false;
            }
            100 => {
                let c = self.channel_mut(group, channel);
                c.rpn.1 = value;
                c.nrpn = false;
            }
            // Selecting a non-registered parameter deselects the registered one.
            99 | 98 => {
                let c = self.channel_mut(group, channel);
                c.rpn = (0x7F, 0x7F);
                c.nrpn = true;
            }
            6 => {
                let c = *self.channel(group, channel);
                self.channel_mut(group, channel).data_msb = value;
                if !c.nrpn {
                    self.registered(group, channel, c.rpn, f64::from(value) * 100.0, value, o);
                }
            }
            38 => {
                let c = *self.channel(group, channel);
                if !c.nrpn && c.rpn == (0, 0) {
                    self.channel_mut(group, channel).range_cents =
                        f64::from(c.data_msb) * 100.0 + f64::from(value);
                    self.retune_channel(group, channel, o);
                }
            }
            120 => {
                // All sound off: the channel's notes end; with no note held
                // anywhere, every tail stops too.
                self.channel_off(group, channel, o);
                if self.held.iter().all(|h| h.voice == u32::MAX) {
                    o.push(SynthOp::Reset);
                }
            }
            123 => self.channel_off(group, channel, o),
            _ => {}
        }
    }

    /// RPN 0 (bend range) and RPN 6 (the MPE Configuration Message). A new
    /// range rescales the bend each channel already holds.
    fn registered(
        &mut self,
        group: u32,
        channel: u32,
        rpn: (u8, u8),
        range_cents: f64,
        count: u8,
        o: &mut Out,
    ) {
        match rpn {
            (0, 0) => {
                self.channel_mut(group, channel).range_cents = range_cents;
                self.retune_channel(group, channel, o);
            }
            (0, 6) => {
                let count = u32::from(count.min(15));
                let (first, end) = match channel {
                    0 => (1, count + 1),
                    15 => (15 - count, 15),
                    _ => (0, 0),
                };
                match channel {
                    0 => self.zones[group as usize].0 = count,
                    15 => self.zones[group as usize].1 = count,
                    _ => {}
                }
                for member in first..end {
                    self.channel_mut(group, member).range_cents = MPE_MEMBER_RANGE_CENTS;
                    self.retune_channel(group, member, o);
                }
            }
            _ => {}
        }
    }

    fn midi1(&mut self, w: u32, o: &mut Out) -> bool {
        let group = (w >> 24) & 0xF;
        let status = (w >> 20) & 0xF;
        let channel = (w >> 16) & 0xF;
        let d1 = (w >> 8) & 0x7F;
        let d2 = w & 0x7F;
        match status {
            0x9 if d2 > 0 => self.note_on(
                group,
                channel,
                d1,
                f64::from(d1) * 100.0,
                d2 as f32 / 127.0,
                o,
            ),
            0x8 | 0x9 => self.note_off(place(group, channel, d1), o),
            0xB => self.controller(group, channel, d1 as u8, d2 as u8, o),
            0xE => {
                let value = f64::from(d1 | (d2 << 7)) - 8192.0;
                self.channel_mut(group, channel).bend = value / 8192.0;
                self.retune_channel(group, channel, o);
            }
            _ => return false,
        }
        true
    }

    fn midi2(&mut self, w0: u32, w1: u32, o: &mut Out) -> bool {
        let group = (w0 >> 24) & 0xF;
        let status = (w0 >> 20) & 0xF;
        let channel = (w0 >> 16) & 0xF;
        let index1 = (w0 >> 8) & 0xFF;
        let index2 = w0 & 0xFF;
        let centred = |v: u32| (f64::from(v) - 2_147_483_648.0) / 2_147_483_648.0;
        match status {
            0x9 => {
                let key = index1 & 0x7F;
                let base = if index2 == 3 {
                    f64::from(w1 & 0xFFFF) / 512.0 * 100.0
                } else {
                    f64::from(key) * 100.0
                };
                let strength = f64::from(w1 >> 16) / 65_535.0;
                self.note_on(group, channel, key, base, strength as f32, o);
            }
            0x8 => self.note_off(place(group, channel, index1 & 0x7F), o),
            0x6 => {
                // Per-note pitch bend, on top of the note's base pitch and the channel's bend.
                let at = place(group, channel, index1 & 0x7F);
                let cents = centred(w1) * PER_NOTE_RANGE_CENTS;
                for h in self
                    .held
                    .iter_mut()
                    .filter(|h| h.place == at && h.voice != u32::MAX)
                {
                    h.per_note_bend_cents = cents;
                }
                self.retune_channel(group, channel, o);
            }
            0x0 if index2 == 3 => {
                // Registered per-note controller 3 (Pitch 7.25) sets the note's base pitch.
                let at = place(group, channel, index1 & 0x7F);
                let cents = f64::from(w1) / 33_554_432.0 * 100.0;
                for h in self
                    .held
                    .iter_mut()
                    .filter(|h| h.place == at && h.voice != u32::MAX)
                {
                    h.base_cents = cents;
                }
                self.retune_channel(group, channel, o);
            }
            0xE => {
                self.channel_mut(group, channel).bend = centred(w1);
                self.retune_channel(group, channel, o);
            }
            0x2 => {
                let units = f64::from(w1 >> 25) * 100.0 + f64::from((w1 >> 18) & 0x7F);
                self.registered(
                    group,
                    channel,
                    (index1 as u8, index2 as u8),
                    units,
                    (w1 >> 25) as u8,
                    o,
                );
            }
            0xB => self.controller(group, channel, index1 as u8, (w1 >> 25) as u8, o),
            _ => return false,
        }
        true
    }

    /// An AAP parameter change (`aapReadMidi2ParameterSysex8`, `aap/ext/midi.h`).
    fn parameter(&mut self, p: &[u32], o: &mut Out) -> bool {
        let group = (p[0] >> 24) & 0xF;
        let channel = p[1] & 0xF;
        if (p[0] >> 24) != 0x50 + group || (p[0] & 0xFF) != 0x7E || p[1] != 0x7F00_0000 + channel {
            return false;
        }
        let index = (p[2] & 0xFFFF) as usize;
        let normalized = f64::from(p[3]) / f64::from(u32::MAX);
        match self.params.get(index) {
            Some(AapParam::Registry {
                id,
                min,
                max,
                steps,
            }) => {
                let plain = if *steps > 0 {
                    min + (normalized * f64::from(*steps)).round()
                } else {
                    min + normalized * (max - min)
                };
                o.push(SynthOp::Param { id: *id, plain });
            }
            Some(AapParam::MotionVibrato) => {
                o.push(SynthOp::MotionVibrato(normalized as f32));
            }
            Some(AapParam::Tremolo) => {
                o.push(SynthOp::Tremolo(normalized as f32));
            }
            None => return false,
        }
        true
    }
}

/// The stream byte of a SysEx8 packet.
fn sysex8_stream(w0: u32) -> u8 {
    ((w0 >> 8) & 0xFF) as u8
}

/// An AAP parameter change (`aapReadMidi2ParameterSysex8`, `aap/ext/midi.h`).
fn is_aap_parameter(p: &[u32]) -> bool {
    let group = (p[0] >> 24) & 0xF;
    (p[0] >> 24) == 0x50 + group && (p[0] & 0xFF) == 0x7E && p[1] == 0x7F00_0000 + (p[1] & 0xF)
}

/// How many 32-bit words the packet that starts with `w0` holds (UMP).
pub fn packet_words(w0: u32) -> usize {
    match w0 >> 28 {
        0x0 | 0x1 | 0x2 | 0x6 | 0x7 => 1,
        0x3 | 0x4 | 0x8 | 0x9 | 0xA => 2,
        0xB | 0xC => 3,
        _ => 4,
    }
}
