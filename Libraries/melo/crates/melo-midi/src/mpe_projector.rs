// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MPE (MIDI Polyphonic Expression) projection that obeys a receiver's
//! measured behaviour.
//!
//! MPE puts each sounding note on its own MIDI 1.0 member channel and sets
//! the note's pitch with that channel's pitch bend. Receivers differ in ways
//! the MPE specification does not settle, and a receiver profile states them:
//! whether a bend sent before the note-on is kept or lost, the bend range and
//! whether a message can set it, and how MPE is switched on. `MpePolicy` is
//! those facts as plain data; `MpeProjector` turns notes into messages under
//! one policy.
//!
//! The projector performs no pitch arithmetic (`KERN-013`): the caller hands
//! it the MIDI 1.0 key number and the note's offset from that key in cents.
//! It allocates nothing (`RT-001`).

use crate::midi1::{
    append_expression, append_rpn, nearest_midi_note, normalized_unipolar_7, pitch_bend_message, velocity_7,
};
use crate::{Midi1Batch, Midi1Message, MidiError, Result};
use melo_realtime_export::{ExpressionSnapshot, SoundingPitch, VoiceId};

/// The most member channels one MPE zone has.
pub const MPE_MEMBER_CAPACITY: usize = 15;

/// The widest bend range the range message can state: 127 twelve-equal steps
/// and 99 cents.
const MAX_PITCH_BEND_RANGE_CENTS: u16 = 12_799;

/// How a receiver's MPE comes to be switched on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MpeEnable {
    /// MPE is on when the receiver starts; nothing is sent.
    AlreadyOn,
    /// The receiver switches MPE on when it gets the MPE configuration
    /// message (registered parameter 6 on the manager channel).
    ConfigurationMessage,
    /// Only a setting inside the receiver switches MPE on; no message does.
    ReceiverSetting,
}

/// One receiver's MPE behaviour, as its profile states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MpePolicy {
    member_count: u8,
    pitch_bend_range_cents: u16,
    pitch_bend_follows_note_on: bool,
    enable: MpeEnable,
    pitch_bend_range_settable: bool,
}

impl MpePolicy {
    /// `member_count` is 1 to 15. `pitch_bend_range_cents` is the bend each
    /// way at full travel, above zero.
    pub const fn new(
        member_count: u8,
        pitch_bend_range_cents: u16,
        pitch_bend_follows_note_on: bool,
        enable: MpeEnable,
        pitch_bend_range_settable: bool,
    ) -> Result<Self> {
        if member_count == 0
            || member_count as usize > MPE_MEMBER_CAPACITY
            || pitch_bend_range_cents == 0
            || pitch_bend_range_cents > MAX_PITCH_BEND_RANGE_CENTS
        {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            member_count,
            pitch_bend_range_cents,
            pitch_bend_follows_note_on,
            enable,
            pitch_bend_range_settable,
        })
    }

    pub const fn member_count(&self) -> u8 {
        self.member_count
    }

    pub const fn pitch_bend_range_cents(&self) -> u16 {
        self.pitch_bend_range_cents
    }

    pub const fn pitch_bend_follows_note_on(&self) -> bool {
        self.pitch_bend_follows_note_on
    }

    pub const fn enable(&self) -> MpeEnable {
        self.enable
    }

    pub const fn pitch_bend_range_settable(&self) -> bool {
        self.pitch_bend_range_settable
    }
}

/// The messages that start one note. `at_note_on` is sent, in order, at the
/// note's own instant; `after_note_on` is sent, in order, at the next instant
/// the carrier can address (one sample later inside a plug-in host). The
/// second batch is empty when the policy lets the bend precede the note-on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MpeNoteStart {
    pub channel: u8,
    pub at_note_on: Midi1Batch<4>,
    pub after_note_on: Midi1Batch<3>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MpeMember {
    voice_id: VoiceId,
    key_number: u8,
}

/// Turns notes into MPE messages under one `MpePolicy`.
///
/// A new note takes a member channel that has never carried a note, lowest
/// first, and otherwise the free channel whose last note ended longest ago,
/// so a note's dying sound keeps its bend for as long as the zone allows. No
/// channel carries two held notes. A note-off changes no bend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MpeProjector {
    policy: MpePolicy,
    members: [Option<MpeMember>; MPE_MEMBER_CAPACITY],
    /// 0 for a channel that has never carried a note; otherwise the clock
    /// value at which its last note ended.
    released_at: [u64; MPE_MEMBER_CAPACITY],
    clock: u64,
}

impl MpeProjector {
    pub const fn new(policy: MpePolicy) -> Self {
        Self {
            policy,
            members: [None; MPE_MEMBER_CAPACITY],
            released_at: [0; MPE_MEMBER_CAPACITY],
            clock: 0,
        }
    }

    pub const fn policy(&self) -> MpePolicy {
        self.policy
    }

    /// The messages that prepare the receiver: the MPE configuration message
    /// when that is how the receiver switches MPE on, and the bend range on
    /// each member channel when the receiver obeys the range message.
    pub fn setup(&self) -> Result<Midi1Batch<96>> {
        let mut batch = Midi1Batch::default();
        if self.policy.enable == MpeEnable::ConfigurationMessage {
            append_rpn(&mut batch, 0, 0, 6, self.policy.member_count, 0)?;
        }
        if self.policy.pitch_bend_range_settable {
            let steps = (self.policy.pitch_bend_range_cents / 100) as u8;
            let cents = (self.policy.pitch_bend_range_cents % 100) as u8;
            for channel in 1..=self.policy.member_count {
                append_rpn(&mut batch, channel, 0, 0, steps, cents)?;
            }
        }
        Ok(batch)
    }

    /// Starts a note at `key_number` sounding `cents` away from that key's
    /// 12-TET pitch. Nothing changes when the note is refused.
    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        key_number: u8,
        cents: f64,
        strength: f32,
        expression: Option<ExpressionSnapshot>,
    ) -> Result<MpeNoteStart> {
        if key_number > 127 {
            return Err(MidiError::NoteOutOfRange);
        }
        if self.member_index(voice_id).is_some() {
            return Err(MidiError::InvalidMessage);
        }
        let bend = self.bend(cents)?;
        let velocity = velocity_7(strength)?;
        let index = self.free_member().ok_or(MidiError::VoiceCapacityExhausted {
            max: usize::from(self.policy.member_count),
        })?;
        let channel = (index + 1) as u8;

        let note_on = Midi1Message::channel(0x90, channel, key_number, velocity)?;
        let bend = pitch_bend_message(channel, bend)?;
        let mut at_note_on = Midi1Batch::default();
        let mut after_note_on = Midi1Batch::default();
        if self.policy.pitch_bend_follows_note_on {
            at_note_on.push(note_on)?;
            after_note_on.push(bend)?;
            if let Some(expression) = expression {
                append_expression(&mut after_note_on, channel, expression)?;
            }
        } else {
            at_note_on.push(bend)?;
            if let Some(expression) = expression {
                append_expression(&mut at_note_on, channel, expression)?;
            }
            at_note_on.push(note_on)?;
        }

        self.members[index] = Some(MpeMember {
            voice_id,
            key_number,
        });
        Ok(MpeNoteStart {
            channel,
            at_note_on,
            after_note_on,
        })
    }

    /// Ends a note. The channel's bend is left as it is, because the note's
    /// dying sound still follows it.
    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<Midi1Batch<1>> {
        let index = self
            .member_index(voice_id)
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let member = self.members[index].expect("matched occupied MPE member");
        let channel = (index + 1) as u8;
        let mut batch = Midi1Batch::default();
        batch.push(Midi1Message::channel(0x80, channel, member.key_number, 0)?)?;
        self.members[index] = None;
        self.clock = self.clock.saturating_add(1);
        self.released_at[index] = self.clock;
        Ok(batch)
    }

    /// Gives a held note a new offset, in cents from its key number's 12-TET
    /// pitch.
    pub fn pitch_update(&self, voice_id: VoiceId, cents: f64) -> Result<Midi1Batch<1>> {
        let index = self
            .member_index(voice_id)
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let mut batch = Midi1Batch::default();
        batch.push(pitch_bend_message((index + 1) as u8, self.bend(cents)?)?)?;
        Ok(batch)
    }

    pub fn expression_update(
        &self,
        voice_id: VoiceId,
        expression: ExpressionSnapshot,
    ) -> Result<Midi1Batch<2>> {
        let index = self
            .member_index(voice_id)
            .ok_or(MidiError::UnmatchedNoteOff)?;
        let mut batch = Midi1Batch::default();
        append_expression(&mut batch, (index + 1) as u8, expression)?;
        Ok(batch)
    }

    /// A control change that a receiver profile maps an expression to: on
    /// the note's member channel, or on the manager channel when no note is
    /// named.
    pub fn mapped_control_update(
        &self,
        voice_id: Option<VoiceId>,
        controller: u8,
        normalized_value: f32,
    ) -> Result<Midi1Batch<1>> {
        if controller > 127 || !normalized_value.is_finite() || !(0.0..=1.0).contains(&normalized_value) {
            return Err(MidiError::InvalidMessage);
        }
        let channel = match voice_id {
            Some(voice_id) => self.channel_of(voice_id).ok_or(MidiError::UnmatchedNoteOff)?,
            None => 0,
        };
        let mut batch = Midi1Batch::default();
        batch.push(Midi1Message::channel(0xB0, channel, controller, normalized_unipolar_7(normalized_value))?)?;
        Ok(batch)
    }

    /// The member channel a held note is on.
    pub fn channel_of(&self, voice_id: VoiceId) -> Option<u8> {
        self.member_index(voice_id).map(|index| (index + 1) as u8)
    }

    pub fn active_voice_count(&self) -> usize {
        self.members.iter().flatten().count()
    }

    /// Forgets every voice and every channel's history.
    pub fn reset(&mut self) {
        *self = Self::new(self.policy);
    }

    fn member_index(&self, voice_id: VoiceId) -> Option<usize> {
        self.members[..usize::from(self.policy.member_count)]
            .iter()
            .position(|entry| entry.is_some_and(|member| member.voice_id == voice_id))
    }

    fn free_member(&self) -> Option<usize> {
        (0..usize::from(self.policy.member_count))
            .filter(|&index| self.members[index].is_none())
            .min_by_key(|&index| self.released_at[index])
    }

    /// The 14-bit bend value for `cents`, sized from the policy's range. The
    /// halves are scaled separately so that the centre is exactly 8192: 8192
    /// steps below it reach 0 and 8191 above it reach 16383.
    fn bend(&self, cents: f64) -> Result<u16> {
        if !cents.is_finite() {
            return Err(MidiError::InvalidMessage);
        }
        let normalized = cents / f64::from(self.policy.pitch_bend_range_cents);
        if !(-1.0..=1.0).contains(&normalized) {
            return Err(MidiError::NoteOutOfRange);
        }
        let scale = if normalized < 0.0 { 8192.0 } else { 8191.0 };
        Ok((8192.0 + normalized * scale).round().clamp(0.0, 16383.0) as u16)
    }
}

/// The MIDI 1.0 Note On for a key on a channel. A Note On never has velocity
/// 0, which MIDI 1.0 reads as a Note Off: the weakest note has velocity 1.
pub fn midi1_note_on(channel: u8, key_number: u8, strength: f32) -> Result<Midi1Message> {
    Midi1Message::channel(0x90, channel, key_number, velocity_7(strength)?.max(1))
}

/// The MIDI 1.0 Note Off for a key on a channel, with release velocity 0.
pub fn midi1_note_off(channel: u8, key_number: u8) -> Result<Midi1Message> {
    Midi1Message::channel(0x80, channel, key_number, 0)
}

/// The MIDI 1.0 message for a controller written with a value of 0 through 1:
/// a control change for controllers 0 through 127, channel pressure for 128
/// and pitch bend (14 bits) for 129, the numbering VST3 uses.
pub fn midi1_controller_write(channel: u8, controller: u8, normalized: f64) -> Result<Midi1Message> {
    if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
        return Err(MidiError::InvalidMessage);
    }
    match controller {
        0..=127 => Midi1Message::channel(0xB0, channel, controller, (normalized * 127.0).round() as u8),
        128 => Midi1Message::channel_short(0xD0, channel, (normalized * 127.0).round() as u8),
        129 => pitch_bend_message(channel, (normalized * 16383.0).round() as u16),
        _ => Err(MidiError::InvalidMessage),
    }
}

/// The MIDI 1.0 key number nearest a sounding pitch (A4 = key 69 = 440 Hz,
/// held to keys 0 through 127) and the pitch's offset from that key in
/// cents. Every MIDI 1.0 route states a note this way.
pub fn key_number_and_cents(pitch: SoundingPitch) -> (u8, f64) {
    nearest_midi_note(pitch)
}
