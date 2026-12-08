// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The shared projector: the one place where a note becomes the records a
//! carrier delivers to a synthesizer.
//!
//! An application selects an output mode for a receiver once, off the audio
//! thread, and turns the receiver's facts into a `RealtimeProjectorPolicy`.
//! `melo_realtime_projector_prepare` makes bounded projection state from that
//! policy, and `melo_realtime_projector_project` turns one neutral event into
//! ordered records. Every application uses these two functions, so two
//! applications cannot send the same plug-in different things.
//!
//! This file only combines the pure encoders (`melo-midi` for MPE, `melo-vst3`
//! for VST3 note events), which may not depend on each other (`DEP-008`). It
//! performs no pitch arithmetic (`KERN-003`): the caller supplies the MIDI 1.0
//! key number and the note's offset from that key in cents, both of which the
//! Kernel computes. Projection allocates nothing and takes no lock (`RT-001`,
//! `RT-003`).
//!
//! One route sends pitch through a tuning table per MIDI channel and puts
//! each note on the channel of its accidental class. Its rule (the channel
//! of each class, what the tables hold, when a note is refused) is
//! `melo_midi::KeyTableProjector`'s. This file hands that projector the
//! note's class, which is the Kernel's
//! (`melo_note_class::NoteClass::accidental_kind`), read from the note's
//! generators from Re, which the caller supplies.

use melo_midi::{
    key_number_and_cents, midi1_controller_write, midi1_note_off, midi1_note_on, AccidentalBank, KeyTableError,
    KeyTablePolicy, KeyTableProjector, KeyTableSharing, KeyTableWrite, Midi1Message, MidiError, MpePolicy,
    MpeProjector, KEY_TABLE_CHANNELS,
};
use melo_note_class::{AccidentalKind, NoteClass};
use melo_realtime_export::{SoundingPitch, VoiceId};
use melo_vst3::hosted::{hosted_note_on, hosted_pitch_update, HostedError, HostedEventKind, HostedTuningMode};

pub use melo_midi::MpeEnable;

/// The most records one setup can produce: the MPE configuration message and
/// the bend range on fifteen member channels.
pub const REALTIME_PROJECTOR_SETUP_RECORDS: usize = 96;

/// The most records one note start, note end or pitch change can produce.
pub const REALTIME_PROJECTOR_NOTE_RECORDS: usize = 2;

/// The most notes one projector holds at once outside MPE.
pub const REALTIME_PROJECTOR_VOICE_CAPACITY: usize = 128;

/// The MIDI channels whose tuning tables the key-table route writes: one for
/// each accidental class, channel indexes 0 through 4.
pub const REALTIME_PROJECTOR_KEY_TABLE_CHANNELS: usize = KEY_TABLE_CHANNELS;

/// VST3's controller number for MIDI channel pressure.
pub const MIDI_CONTROLLER_CHANNEL_PRESSURE: i16 = 128;

/// VST3's controller number for MIDI pitch bend.
pub const MIDI_CONTROLLER_PITCH_BEND: i16 = 129;

/// How a receiver tells one sounding note from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteIdentity {
    /// By the note id each note-on carries: two notes with one key number
    /// sound separately.
    NoteId,
    /// By channel and key number.
    ChannelAndKey,
    /// By key number alone.
    Key,
    /// Not known. Every note is sent and the receiver does what it does.
    Unknown,
}

/// The form in which a receiver is sent each note's pitch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeProjectorRoute {
    /// VST3 note-on with a zero `tuning` field, then a tuning note expression
    /// carrying the whole offset.
    Vst3TuningExpression,
    /// VST3 note-on with the offset in its `tuning` field.
    Vst3NoteOnTuning,
    /// CLAP (CLever Audio Plug-in) note-on, then a CLAP tuning note
    /// expression that carries the whole offset, addressed by note id.
    ClapTuningExpression,
    /// One note per MIDI 1.0 member channel, the offset in that channel's
    /// pitch bend.
    Mpe(MpePolicy),
    /// The key number alone: the receiver sounds that key's 12-TET pitch.
    KeyNumberOnly,
    /// A tuning table per MIDI channel, which the receiver reads (an MTS-ESP
    /// client; MTS-ESP is ODDSound's shared tuning table). A note goes on the
    /// channel of its accidental class, and before a note-on the key's offset
    /// is set in that channel's table, unless the table already holds it:
    /// the rule is `melo_midi::KeyTableProjector`'s. `held_notes_follow` says
    /// whether a sounding note follows a change to its key's table entry.
    KeyTablePerAccidentalClass { held_notes_follow: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealtimeProjectorPolicy {
    pub route: RealtimeProjectorRoute,
    pub identity: NoteIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeProjectorInputKind {
    /// The messages that prepare the receiver before any note.
    Setup,
    NoteStart,
    NoteEnd,
    /// A new offset for a held note.
    PitchChange,
    /// Forget every voice. Produces no records.
    Reset,
}

/// One neutral event. `voice` is the note's non-zero token, unique among
/// sounding notes; `key_number` and `cents` are the Kernel's conventional key
/// number and the note's offset from it; `strength` is 0 through 1;
/// `generators_from_re` is the note's generators from Re (`nGen`), which
/// name its note-class, when the caller states them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RealtimeProjectorInput {
    pub kind: RealtimeProjectorInputKind,
    pub voice: u64,
    pub key_number: i16,
    pub cents: f64,
    pub strength: f32,
    pub generators_from_re: Option<i32>,
}

impl RealtimeProjectorInput {
    const fn new(kind: RealtimeProjectorInputKind, voice: u64) -> Self {
        Self {
            kind,
            voice,
            key_number: 0,
            cents: 0.0,
            strength: 0.0,
            generators_from_re: None,
        }
    }

    pub const fn setup() -> Self {
        Self::new(RealtimeProjectorInputKind::Setup, 0)
    }

    pub const fn reset() -> Self {
        Self::new(RealtimeProjectorInputKind::Reset, 0)
    }

    pub const fn note_start(voice: u64, key_number: i16, cents: f64, strength: f32) -> Self {
        Self {
            key_number,
            cents,
            strength,
            ..Self::new(RealtimeProjectorInputKind::NoteStart, voice)
        }
    }

    /// A note start that also states the note's generators from Re, taken
    /// from the Kernel. The key-table route reads the note's accidental class
    /// from them; every other route sends the note as `note_start` does.
    pub const fn note_start_with_generators(
        voice: u64,
        key_number: i16,
        cents: f64,
        strength: f32,
        generators_from_re: i32,
    ) -> Self {
        Self {
            generators_from_re: Some(generators_from_re),
            ..Self::note_start(voice, key_number, cents, strength)
        }
    }

    /// A note stated by its sounding frequency: the Kernel's nearest MIDI 1.0
    /// key number and the offset from it are taken here, so that a caller
    /// holding only a frequency does no pitch arithmetic of its own.
    pub fn note_start_at_frequency(voice: u64, frequency_hz: f64, strength: f32) -> Result<Self, RealtimeProjectorError> {
        let pitch =
            SoundingPitch::from_frequency_hz(frequency_hz).map_err(|_| RealtimeProjectorError::FrequencyOutOfRange)?;
        let (key_number, cents) = key_number_and_cents(pitch);
        Ok(Self::note_start(voice, i16::from(key_number), cents, strength))
    }

    pub const fn note_end(voice: u64) -> Self {
        Self::new(RealtimeProjectorInputKind::NoteEnd, voice)
    }

    pub const fn pitch_change(voice: u64, cents: f64) -> Self {
        Self {
            cents,
            ..Self::new(RealtimeProjectorInputKind::PitchChange, voice)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RealtimeProjectorRecordKind {
    NoteOn,
    #[default]
    NoteOff,
    /// A tuning note expression for `note_id`. `tuning_cents` is the whole
    /// offset in cents, which a CLAP carrier uses; `value` is the same offset
    /// as VST3's normalized value.
    TuningExpression,
    /// A MIDI 1.0 controller, channel pressure (128) or pitch bend (129) on
    /// `channel`; `value` is normalized to 0 through 1. A VST3 carrier writes
    /// it to the plug-in parameter that the plug-in maps to that controller on
    /// that channel.
    MidiControllerWrite,
    /// Sets one key's pitch in one channel's tuning table: `key_number` on
    /// `channel` sounds `tuning_cents` from that key's 12-TET pitch. It is
    /// delivered at its instant, before the records that follow it.
    KeyTableWrite,
}

/// One thing for a carrier to deliver. Fields a kind does not use are zero.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RealtimeProjectorRecord {
    pub kind: RealtimeProjectorRecordKind,
    /// False: deliver at the event's own instant, in record order. True:
    /// deliver at the next instant the carrier can address, which inside a
    /// plug-in host is one sample later.
    pub after_note_on: bool,
    pub channel: i16,
    pub key_number: i16,
    pub note_id: i32,
    /// On a note-on: the VST3 `tuning` field, in cents. On a tuning
    /// expression: the whole offset, in cents. On a key-table write: the
    /// key's offset from its 12-TET pitch, in cents.
    pub tuning_cents: f32,
    pub velocity: f32,
    pub controller: i16,
    pub value: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeProjectorError {
    /// The output holds fewer records than this event needs. Nothing changed.
    OutputTooSmall { needed: usize },
    /// The token is zero or too large to be a VST3 note id.
    VoiceTokenInvalid,
    VoiceAlreadySounding,
    VoiceUnknown,
    VoiceCapacityExhausted,
    KeyNumberOutOfRange,
    CentsOutOfRange,
    StrengthOutOfRange,
    /// This route sets pitch only at note start.
    HeldNotePitchChangeUnsupported,
    /// The frequency is not a sounding pitch.
    FrequencyOutOfRange,
    /// The record is a tuning note expression or a key-table write, which
    /// MIDI 1.0 cannot carry.
    NotAMidi1Message,
    /// A channel, key number, controller or value is outside what MIDI 1.0 carries.
    Midi1FieldOutOfRange,
    /// The key-table route puts a note on the channel of its accidental
    /// class, and this note start states no generators from Re, or states
    /// generators outside the note-class range. Nothing changed.
    AccidentalClassUnknown,
    /// The key-table route holds one offset for one key of one channel, and
    /// that entry cannot take the offset asked for: at a note start a
    /// sounding note holds it at another offset, and at a held note's change
    /// another note, with other generators from Re, sounds there too.
    /// Nothing changed.
    KeyTableEntryInUse,
}

impl core::fmt::Display for RealtimeProjectorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::OutputTooSmall { .. } => "the output holds fewer records than this event needs",
            Self::VoiceTokenInvalid => "the voice token is zero or too large",
            Self::VoiceAlreadySounding => "a note with this voice token is already sounding",
            Self::VoiceUnknown => "no sounding note has this voice token",
            Self::VoiceCapacityExhausted => "every voice the receiver can be sent is in use",
            Self::KeyNumberOutOfRange => "the key number is outside 0 through 127",
            Self::CentsOutOfRange => "the offset in cents is outside what this route can carry",
            Self::StrengthOutOfRange => "the note strength is outside 0 through 1",
            Self::HeldNotePitchChangeUnsupported => "this route sets pitch only at note start",
            Self::FrequencyOutOfRange => "the frequency is not a sounding pitch",
            Self::NotAMidi1Message => "a tuning note expression or a key-table write is not a MIDI 1.0 message",
            Self::Midi1FieldOutOfRange => "a channel, key number, controller or value is outside MIDI 1.0",
            Self::AccidentalClassUnknown => "the note start states no generators from Re within the note-class range",
            Self::KeyTableEntryInUse => "another sounding note holds this key of this channel's table",
        })
    }
}

impl std::error::Error for RealtimeProjectorError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveVoice {
    token: u64,
    key_number: i16,
    /// The note id that the note-on on the wire carried. Notes that share a
    /// key at a receiver that knows notes only by key share this id.
    wire_note_id: i32,
}

/// The Kernel's accidental class of a note-class, as the MIDI codec names
/// it. `None` when the generators from Re name no note-class.
fn accidental_bank(generators_from_re: i32) -> Option<AccidentalBank> {
    let class = NoteClass::from_nGen(generators_from_re).ok()?;
    Some(match class.accidental_kind() {
        AccidentalKind::Natural => AccidentalBank::Natural,
        AccidentalKind::Flat => AccidentalBank::Flat,
        AccidentalKind::Sharp => AccidentalBank::Sharp,
        AccidentalKind::DoubleFlat => AccidentalBank::DoubleFlat,
        AccidentalKind::DoubleSharp => AccidentalBank::DoubleSharp,
    })
}

fn key_table_error(error: KeyTableError) -> RealtimeProjectorError {
    match error {
        KeyTableError::VoiceAlreadySounding => RealtimeProjectorError::VoiceAlreadySounding,
        KeyTableError::VoiceUnknown => RealtimeProjectorError::VoiceUnknown,
        KeyTableError::VoiceCapacityExhausted => RealtimeProjectorError::VoiceCapacityExhausted,
        KeyTableError::KeyNumberOutOfRange => RealtimeProjectorError::KeyNumberOutOfRange,
        KeyTableError::CentsOutOfRange => RealtimeProjectorError::CentsOutOfRange,
        KeyTableError::EntryInUse => RealtimeProjectorError::KeyTableEntryInUse,
        KeyTableError::HeldNotesDoNotFollow => RealtimeProjectorError::HeldNotePitchChangeUnsupported,
    }
}

/// One table entry to set, as the record a carrier delivers.
fn key_table_record(write: KeyTableWrite) -> RealtimeProjectorRecord {
    RealtimeProjectorRecord {
        kind: RealtimeProjectorRecordKind::KeyTableWrite,
        channel: i16::from(write.channel),
        key_number: i16::from(write.key_number),
        tuning_cents: write.cents,
        ..RealtimeProjectorRecord::default()
    }
}

/// Bounded projection state for one receiver.
#[derive(Debug, Clone, PartialEq)]
pub struct RealtimeProjector {
    policy: RealtimeProjectorPolicy,
    mpe: Option<MpeProjector>,
    /// The key-table route's projector. It is made when the state is
    /// prepared, off the audio thread, and is boxed so that the state of
    /// every other route stays small.
    key_table: Option<Box<KeyTableProjector>>,
    voices: [Option<ActiveVoice>; REALTIME_PROJECTOR_VOICE_CAPACITY],
}

/// A selected route and a receiver's resolved facts become bounded projection
/// state. This selects nothing; selection is the session's.
pub fn melo_realtime_projector_prepare(policy: RealtimeProjectorPolicy) -> RealtimeProjector {
    RealtimeProjector {
        policy,
        mpe: match policy.route {
            RealtimeProjectorRoute::Mpe(mpe) => Some(MpeProjector::new(mpe)),
            _ => None,
        },
        // How the receiver tells notes apart says what it does with a
        // second note-on for a sounding key.
        key_table: match policy.route {
            RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow } => {
                Some(Box::new(KeyTableProjector::new(KeyTablePolicy {
                    sharing: match policy.identity {
                        NoteIdentity::Key => KeyTableSharing::Key,
                        NoteIdentity::ChannelAndKey => KeyTableSharing::ChannelAndKey,
                        NoteIdentity::NoteId | NoteIdentity::Unknown => KeyTableSharing::Apart,
                    },
                    held_notes_follow,
                })))
            }
            _ => None,
        },
        voices: [None; REALTIME_PROJECTOR_VOICE_CAPACITY],
    }
}

/// One neutral event and the prepared state give ordered records, written to
/// `out`; the count is returned. On any error nothing has changed.
pub fn melo_realtime_projector_project(
    projector: &mut RealtimeProjector,
    input: RealtimeProjectorInput,
    out: &mut [RealtimeProjectorRecord],
) -> Result<usize, RealtimeProjectorError> {
    match input.kind {
        RealtimeProjectorInputKind::Setup => projector.setup(out),
        RealtimeProjectorInputKind::Reset => {
            if let Some(mpe) = projector.mpe.as_mut() {
                mpe.reset();
            }
            if let Some(key_table) = projector.key_table.as_mut() {
                key_table.reset();
            }
            projector.voices = [None; REALTIME_PROJECTOR_VOICE_CAPACITY];
            Ok(0)
        }
        RealtimeProjectorInputKind::NoteStart => projector.note_start(input, out),
        RealtimeProjectorInputKind::NoteEnd => projector.note_end(input.voice, out),
        RealtimeProjectorInputKind::PitchChange => projector.pitch_change(input.voice, input.cents, out),
    }
}

fn need(out: &[RealtimeProjectorRecord], needed: usize) -> Result<(), RealtimeProjectorError> {
    if out.len() < needed {
        Err(RealtimeProjectorError::OutputTooSmall { needed })
    } else {
        Ok(())
    }
}

fn note_id(token: u64) -> Result<i32, RealtimeProjectorError> {
    match i32::try_from(token) {
        Ok(id) if id > 0 => Ok(id),
        _ => Err(RealtimeProjectorError::VoiceTokenInvalid),
    }
}

/// One MIDI 1.0 channel message as the record a carrier delivers.
fn midi_record(message: &Midi1Message, note_id: i32, strength: f32, after_note_on: bool) -> RealtimeProjectorRecord {
    let bytes = message.bytes();
    let channel = i16::from(bytes[0] & 0x0F);
    let base = RealtimeProjectorRecord {
        after_note_on,
        channel,
        ..RealtimeProjectorRecord::default()
    };
    match bytes[0] & 0xF0 {
        0x90 => RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::NoteOn,
            key_number: i16::from(bytes[1]),
            note_id,
            velocity: strength,
            ..base
        },
        0x80 => RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::NoteOff,
            key_number: i16::from(bytes[1]),
            note_id,
            ..base
        },
        0xE0 => RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::MidiControllerWrite,
            controller: MIDI_CONTROLLER_PITCH_BEND,
            value: f64::from(u16::from(bytes[1]) | (u16::from(bytes[2]) << 7)) / 16383.0,
            ..base
        },
        0xD0 => RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::MidiControllerWrite,
            controller: MIDI_CONTROLLER_CHANNEL_PRESSURE,
            value: f64::from(bytes[1]) / 127.0,
            ..base
        },
        _ => RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::MidiControllerWrite,
            controller: i16::from(bytes[1]),
            value: f64::from(bytes[2]) / 127.0,
            ..base
        },
    }
}

fn mpe_error(error: MidiError) -> RealtimeProjectorError {
    match error {
        MidiError::VoiceCapacityExhausted { .. } => RealtimeProjectorError::VoiceCapacityExhausted,
        MidiError::UnmatchedNoteOff => RealtimeProjectorError::VoiceUnknown,
        MidiError::NoteOutOfRange => RealtimeProjectorError::CentsOutOfRange,
        _ => RealtimeProjectorError::VoiceAlreadySounding,
    }
}

fn hosted_error(error: HostedError) -> RealtimeProjectorError {
    match error {
        HostedError::NoteIdMissing => RealtimeProjectorError::VoiceTokenInvalid,
        HostedError::KeyNumberOutOfRange => RealtimeProjectorError::KeyNumberOutOfRange,
        HostedError::CentsOutOfRange => RealtimeProjectorError::CentsOutOfRange,
        HostedError::VelocityOutOfRange => RealtimeProjectorError::StrengthOutOfRange,
        HostedError::HeldNotePitchChangeUnsupported => RealtimeProjectorError::HeldNotePitchChangeUnsupported,
    }
}

impl RealtimeProjector {
    pub const fn policy(&self) -> RealtimeProjectorPolicy {
        self.policy
    }

    /// The notes now held.
    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().flatten().count()
    }

    fn voice_index(&self, token: u64) -> Option<usize> {
        self.voices
            .iter()
            .position(|entry| entry.is_some_and(|voice| voice.token == token))
    }

    /// True when this receiver cannot sound two notes with one key number
    /// apart on this route, so such notes share one key held until the last
    /// of them ends.
    fn shares_keys(&self) -> bool {
        !matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_))
            && matches!(self.policy.identity, NoteIdentity::Key | NoteIdentity::ChannelAndKey)
    }

    fn hosted_mode(&self) -> Option<HostedTuningMode> {
        match self.policy.route {
            RealtimeProjectorRoute::Vst3TuningExpression | RealtimeProjectorRoute::ClapTuningExpression => {
                Some(HostedTuningMode::TuningExpression)
            }
            RealtimeProjectorRoute::Vst3NoteOnTuning => Some(HostedTuningMode::NoteOnTuning),
            _ => None,
        }
    }

    fn setup(&mut self, out: &mut [RealtimeProjectorRecord]) -> Result<usize, RealtimeProjectorError> {
        let Some(mpe) = self.mpe.as_ref() else {
            return Ok(0);
        };
        let batch = mpe.setup().map_err(mpe_error)?;
        let messages = batch.as_slice();
        need(out, messages.len())?;
        for (record, message) in out.iter_mut().zip(messages) {
            *record = midi_record(message, 0, 0.0, false);
        }
        Ok(messages.len())
    }

    fn note_start(
        &mut self,
        input: RealtimeProjectorInput,
        out: &mut [RealtimeProjectorRecord],
    ) -> Result<usize, RealtimeProjectorError> {
        let id = note_id(input.voice)?;
        if !(0..=127).contains(&input.key_number) {
            return Err(RealtimeProjectorError::KeyNumberOutOfRange);
        }
        if !input.cents.is_finite() {
            return Err(RealtimeProjectorError::CentsOutOfRange);
        }
        if !input.strength.is_finite() || !(0.0..=1.0).contains(&input.strength) {
            return Err(RealtimeProjectorError::StrengthOutOfRange);
        }
        if self.voice_index(input.voice).is_some() {
            return Err(RealtimeProjectorError::VoiceAlreadySounding);
        }
        let slot = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(RealtimeProjectorError::VoiceCapacityExhausted)?;

        if let Some(mpe) = self.mpe.as_mut() {
            need(out, REALTIME_PROJECTOR_NOTE_RECORDS)?;
            let voice_id = VoiceId::new(input.voice).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            let start = mpe
                .note_on(voice_id, input.key_number as u8, input.cents, input.strength, None)
                .map_err(mpe_error)?;
            let mut count = 0;
            for message in start.at_note_on.as_slice() {
                out[count] = midi_record(message, id, input.strength, false);
                count += 1;
            }
            for message in start.after_note_on.as_slice() {
                out[count] = midi_record(message, id, input.strength, true);
                count += 1;
            }
            self.voices[slot] = Some(ActiveVoice {
                token: input.voice,
                key_number: input.key_number,
                wire_note_id: id,
            });
            return Ok(count);
        }

        if let Some(key_table) = self.key_table.as_mut() {
            let (generators, bank) = input
                .generators_from_re
                .and_then(|generators| Some((generators, accidental_bank(generators)?)))
                .ok_or(RealtimeProjectorError::AccidentalClassUnknown)?;
            need(out, REALTIME_PROJECTOR_NOTE_RECORDS)?;
            let voice_id = VoiceId::new(input.voice).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            let start = key_table
                .note_on(voice_id, input.key_number as u8, input.cents, generators, bank)
                .map_err(key_table_error)?;
            let mut count = 0;
            if let Some(write) = start.write {
                out[count] = key_table_record(write);
                count += 1;
            }
            // A note that joins a sounding one is sent no note-on, and ends
            // with that note's id.
            let wire_note_id = if start.sounds_as == voice_id {
                out[count] = RealtimeProjectorRecord {
                    kind: RealtimeProjectorRecordKind::NoteOn,
                    channel: i16::from(start.channel),
                    key_number: input.key_number,
                    note_id: id,
                    velocity: input.strength,
                    ..RealtimeProjectorRecord::default()
                };
                count += 1;
                id
            } else {
                let joined = start.sounds_as.token().get();
                self.voices
                    .iter()
                    .flatten()
                    .find(|voice| voice.token == joined)
                    .map_or(id, |voice| voice.wire_note_id)
            };
            self.voices[slot] = Some(ActiveVoice {
                token: input.voice,
                key_number: input.key_number,
                wire_note_id,
            });
            return Ok(count);
        }

        // A receiver that knows notes only by key is sent one note-on per
        // key; later notes on that key join it.
        if self.shares_keys() {
            if let Some(holder) = self
                .voices
                .iter()
                .flatten()
                .find(|voice| voice.key_number == input.key_number)
            {
                let wire_note_id = holder.wire_note_id;
                self.voices[slot] = Some(ActiveVoice {
                    token: input.voice,
                    key_number: input.key_number,
                    wire_note_id,
                });
                return Ok(0);
            }
        }

        let count = match self.hosted_mode() {
            Some(mode) => {
                let batch = hosted_note_on(mode, id, input.key_number, input.cents, input.strength)
                    .map_err(hosted_error)?;
                let events = batch.as_slice();
                need(out, events.len())?;
                for (record, event) in out.iter_mut().zip(events) {
                    *record = match event.kind {
                        HostedEventKind::NoteExpression => RealtimeProjectorRecord {
                            kind: RealtimeProjectorRecordKind::TuningExpression,
                            note_id: event.note_id,
                            tuning_cents: input.cents as f32,
                            value: event.expression_value,
                            ..RealtimeProjectorRecord::default()
                        },
                        _ => RealtimeProjectorRecord {
                            kind: RealtimeProjectorRecordKind::NoteOn,
                            key_number: event.key_number,
                            note_id: event.note_id,
                            tuning_cents: event.tuning_cents,
                            velocity: event.velocity,
                            ..RealtimeProjectorRecord::default()
                        },
                    };
                }
                events.len()
            }
            None => {
                need(out, 1)?;
                out[0] = RealtimeProjectorRecord {
                    kind: RealtimeProjectorRecordKind::NoteOn,
                    key_number: input.key_number,
                    note_id: id,
                    velocity: input.strength,
                    ..RealtimeProjectorRecord::default()
                };
                1
            }
        };
        self.voices[slot] = Some(ActiveVoice {
            token: input.voice,
            key_number: input.key_number,
            wire_note_id: id,
        });
        Ok(count)
    }

    fn note_end(&mut self, token: u64, out: &mut [RealtimeProjectorRecord]) -> Result<usize, RealtimeProjectorError> {
        let index = self.voice_index(token).ok_or(RealtimeProjectorError::VoiceUnknown)?;
        let voice = self.voices[index].expect("matched occupied voice");

        if let Some(mpe) = self.mpe.as_mut() {
            need(out, 1)?;
            let voice_id = VoiceId::new(token).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            let batch = mpe.note_off(voice_id).map_err(mpe_error)?;
            out[0] = midi_record(&batch.as_slice()[0], voice.wire_note_id, 0.0, false);
            self.voices[index] = None;
            return Ok(1);
        }

        if let Some(key_table) = self.key_table.as_mut() {
            need(out, 1)?;
            let voice_id = VoiceId::new(token).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            let end = key_table.note_off(voice_id).map_err(key_table_error)?;
            self.voices[index] = None;
            if !end.released {
                return Ok(0);
            }
            out[0] = RealtimeProjectorRecord {
                kind: RealtimeProjectorRecordKind::NoteOff,
                channel: i16::from(end.channel),
                key_number: voice.key_number,
                note_id: voice.wire_note_id,
                ..RealtimeProjectorRecord::default()
            };
            return Ok(1);
        }

        let key_still_held = self.shares_keys()
            && self
                .voices
                .iter()
                .enumerate()
                .any(|(other, entry)| other != index && entry.is_some_and(|held| held.key_number == voice.key_number));
        if key_still_held {
            self.voices[index] = None;
            return Ok(0);
        }
        need(out, 1)?;
        out[0] = RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::NoteOff,
            key_number: voice.key_number,
            note_id: voice.wire_note_id,
            ..RealtimeProjectorRecord::default()
        };
        self.voices[index] = None;
        Ok(1)
    }

    fn pitch_change(
        &mut self,
        token: u64,
        cents: f64,
        out: &mut [RealtimeProjectorRecord],
    ) -> Result<usize, RealtimeProjectorError> {
        let index = self.voice_index(token).ok_or(RealtimeProjectorError::VoiceUnknown)?;
        let voice = self.voices[index].expect("matched occupied voice");
        if !cents.is_finite() {
            return Err(RealtimeProjectorError::CentsOutOfRange);
        }
        need(out, 1)?;
        if let Some(key_table) = self.key_table.as_mut() {
            let voice_id = VoiceId::new(token).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            return match key_table.pitch_update(voice_id, cents).map_err(key_table_error)? {
                Some(write) => {
                    out[0] = key_table_record(write);
                    Ok(1)
                }
                None => Ok(0),
            };
        }
        if let Some(mpe) = self.mpe.as_ref() {
            let voice_id = VoiceId::new(token).ok_or(RealtimeProjectorError::VoiceTokenInvalid)?;
            let batch = mpe.pitch_update(voice_id, cents).map_err(mpe_error)?;
            out[0] = midi_record(&batch.as_slice()[0], voice.wire_note_id, 0.0, false);
            return Ok(1);
        }
        let mode = self
            .hosted_mode()
            .ok_or(RealtimeProjectorError::HeldNotePitchChangeUnsupported)?;
        let event = hosted_pitch_update(mode, voice.wire_note_id, cents).map_err(hosted_error)?;
        out[0] = RealtimeProjectorRecord {
            kind: RealtimeProjectorRecordKind::TuningExpression,
            note_id: event.note_id,
            tuning_cents: cents as f32,
            value: event.expression_value,
            ..RealtimeProjectorRecord::default()
        };
        Ok(1)
    }
}

/// One MIDI 1.0 channel message: its bytes and how many of them count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RealtimeProjectorMidi1 {
    pub bytes: [u8; 3],
    pub length: u8,
}

/// One projected record as the MIDI 1.0 message a MIDI port, or a plug-in
/// that takes MIDI bytes, is sent: a note-on, a note-off, or a controller
/// write (a control change, channel pressure for controller 128, pitch bend
/// for controller 129). A tuning note expression and a key-table write are
/// refused: MIDI 1.0 has no such message. The caller keeps the records' order and their
/// `after_note_on` timing.
pub fn melo_realtime_projector_midi1(
    record: &RealtimeProjectorRecord,
) -> Result<RealtimeProjectorMidi1, RealtimeProjectorError> {
    let seven_bit = |value: i16| u8::try_from(value).map_err(|_| RealtimeProjectorError::Midi1FieldOutOfRange);
    let channel = seven_bit(record.channel)?;
    let message = match record.kind {
        RealtimeProjectorRecordKind::NoteOn => midi1_note_on(channel, seven_bit(record.key_number)?, record.velocity),
        RealtimeProjectorRecordKind::NoteOff => midi1_note_off(channel, seven_bit(record.key_number)?),
        RealtimeProjectorRecordKind::MidiControllerWrite => {
            midi1_controller_write(channel, seven_bit(record.controller)?, record.value)
        }
        RealtimeProjectorRecordKind::TuningExpression | RealtimeProjectorRecordKind::KeyTableWrite => {
            return Err(RealtimeProjectorError::NotAMidi1Message)
        }
    }
    .map_err(|_| RealtimeProjectorError::Midi1FieldOutOfRange)?;
    let mut bytes = [0; 3];
    bytes[..message.bytes().len()].copy_from_slice(message.bytes());
    Ok(RealtimeProjectorMidi1 {
        bytes,
        length: message.bytes().len() as u8,
    })
}
