// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Key-table projection: pitch reaches the receiver through a tuning table
//! per MIDI channel, and each note goes on the channel of its accidental
//! class.
//!
//! Some receivers read a table that states the pitch of each MIDI 1.0 key
//! number, with a table of its own for each MIDI channel (the clients of
//! MTS-ESP, ODDSound's shared tuning table, which one master program sets).
//! One key number then sounds as many pitches at once as there are channel
//! tables. `KeyTableProjector` uses five tables, one for each accidental
//! class, in the order of `AccidentalBank::channel`: natural notes, single
//! flats, single sharps, double flats, double sharps. Before a note-on it
//! says which table entry to set, unless the table already holds the note's
//! offset. One entry holds one offset, so a note that needs a sounding entry
//! at another offset is refused.
//!
//! Two notes with the same generators from Re on one key of one channel are
//! one note sounded twice: a change of tuning moves both by the same amount.
//! So a held note is moved by setting its entry unless a note with other
//! generators sounds there too; the same change arriving for the second
//! sounding finds the entry already set and sets nothing.
//!
//! The projector performs no pitch arithmetic (`KERN-013`) and decides no
//! note's class: the caller hands it the MIDI 1.0 key number, the note's
//! offset from that key in cents, the note's generators from Re and the
//! note's accidental class, all of which the Kernel gives. It forms no message; a carrier turns what it
//! returns into table writes and note messages. It allocates nothing
//! (`RT-001`).

use crate::AccidentalBank;
use melo_realtime_export::VoiceId;

/// The channel tables the projector writes: one for each accidental class,
/// channel indexes 0 through 4.
pub const KEY_TABLE_CHANNELS: usize = 5;

/// The most notes one projector holds at once.
pub const KEY_TABLE_VOICE_CAPACITY: usize = 128;

/// What the receiver does with a second note-on for a key that already
/// sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTableSharing {
    /// It sounds each note-on apart, or nothing is known: every note is sent
    /// a note-on of its own.
    Apart,
    /// One key of one channel sounds once: a second note there joins the
    /// first.
    ChannelAndKey,
    /// One key sounds once, whatever the channel.
    Key,
}

/// One receiver's behaviour with its tuning tables, as its profile states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyTablePolicy {
    pub sharing: KeyTableSharing,
    /// A sounding note follows a change to its key's table entry.
    pub held_notes_follow: bool,
}

/// Why the projector refused. Nothing has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTableError {
    VoiceAlreadySounding,
    VoiceUnknown,
    VoiceCapacityExhausted,
    KeyNumberOutOfRange,
    CentsOutOfRange,
    /// The entry for this key of this channel cannot take the offset asked
    /// for. At a note start: a sounding note holds it at another offset. At
    /// a held note's change: another note, with other generators from Re,
    /// sounds there too.
    EntryInUse,
    /// The receiver's sounding notes do not follow a table change.
    HeldNotesDoNotFollow,
}

/// One table entry to set: `key_number` on `channel` sounds `cents` from
/// that key's 12-TET pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyTableWrite {
    pub channel: u8,
    pub key_number: u8,
    pub cents: f32,
}

/// What starts one note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyTableNoteStart {
    /// The channel the note sounds on.
    pub channel: u8,
    /// The entry to set before the note-on. `None` when the table already
    /// holds the note's offset.
    pub write: Option<KeyTableWrite>,
    /// The note whose note-on carries this note: the note itself, which is
    /// then sent a note-on on `channel`, or the sounding note it joins, and
    /// then no note-on is sent.
    pub sounds_as: VoiceId,
}

/// What ends one note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyTableNoteEnd {
    pub channel: u8,
    pub key_number: u8,
    /// The note whose note-on carried this note.
    pub sounds_as: VoiceId,
    /// True: send the note-off for `sounds_as`. False: another note still
    /// sounds through that note-on.
    pub released: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyTableVoice {
    voice_id: VoiceId,
    key_number: u8,
    generators_from_re: i32,
    /// The channel of the note-on that carries this note.
    channel: u8,
    /// The note whose note-on carries this note.
    sounds_as: VoiceId,
}

/// Turns notes into table writes and channels under one `KeyTablePolicy`.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyTableProjector {
    policy: KeyTablePolicy,
    voices: [Option<KeyTableVoice>; KEY_TABLE_VOICE_CAPACITY],
    /// What each channel's table was last sent for each key, in cents from
    /// the key's 12-TET pitch. Every entry starts at 12-TET, which is what a
    /// carrier sets the tables to before the first note.
    cents: [[f32; 128]; KEY_TABLE_CHANNELS],
}

impl KeyTableProjector {
    pub const fn new(policy: KeyTablePolicy) -> Self {
        Self {
            policy,
            voices: [None; KEY_TABLE_VOICE_CAPACITY],
            cents: [[0.0; 128]; KEY_TABLE_CHANNELS],
        }
    }

    pub const fn policy(&self) -> KeyTablePolicy {
        self.policy
    }

    /// Starts a note at `key_number` sounding `cents` away from that key's
    /// 12-TET pitch, on the channel of its accidental class.
    /// `generators_from_re` says which note it is, and `bank` is that note's
    /// accidental class.
    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        key_number: u8,
        cents: f64,
        generators_from_re: i32,
        bank: AccidentalBank,
    ) -> Result<KeyTableNoteStart, KeyTableError> {
        if key_number > 127 {
            return Err(KeyTableError::KeyNumberOutOfRange);
        }
        let cents = offset(cents)?;
        if self.index_of(voice_id).is_some() {
            return Err(KeyTableError::VoiceAlreadySounding);
        }
        let slot = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(KeyTableError::VoiceCapacityExhausted)?;
        let channel = bank.channel();
        // The sounding note this receiver cannot tell the new one from: the
        // one on this key, of this channel unless the receiver sounds a key
        // once whatever the channel.
        let any_channel = self.policy.sharing == KeyTableSharing::Key;
        let holder = self
            .voices
            .iter()
            .flatten()
            .find(|voice| voice.key_number == key_number && (any_channel || voice.channel == channel))
            .copied();
        if let Some(holder) = holder {
            if self.cents[usize::from(holder.channel)][usize::from(key_number)] != cents {
                return Err(KeyTableError::EntryInUse);
            }
            if self.policy.sharing != KeyTableSharing::Apart {
                self.voices[slot] = Some(KeyTableVoice {
                    voice_id,
                    key_number,
                    generators_from_re,
                    channel: holder.channel,
                    sounds_as: holder.sounds_as,
                });
                return Ok(KeyTableNoteStart {
                    channel: holder.channel,
                    write: None,
                    sounds_as: holder.sounds_as,
                });
            }
        }
        let entry = &mut self.cents[usize::from(channel)][usize::from(key_number)];
        let write = (*entry != cents).then_some(KeyTableWrite {
            channel,
            key_number,
            cents,
        });
        *entry = cents;
        self.voices[slot] = Some(KeyTableVoice {
            voice_id,
            key_number,
            generators_from_re,
            channel,
            sounds_as: voice_id,
        });
        Ok(KeyTableNoteStart {
            channel,
            write,
            sounds_as: voice_id,
        })
    }

    /// Ends a note. The table keeps the entry.
    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<KeyTableNoteEnd, KeyTableError> {
        let index = self.index_of(voice_id).ok_or(KeyTableError::VoiceUnknown)?;
        let voice = self.voices[index].expect("matched occupied voice");
        self.voices[index] = None;
        let released = !self.voices.iter().flatten().any(|other| other.sounds_as == voice.sounds_as);
        Ok(KeyTableNoteEnd {
            channel: voice.channel,
            key_number: voice.key_number,
            sounds_as: voice.sounds_as,
            released,
        })
    }

    /// Gives a held note a new offset, in cents from its key number's 12-TET
    /// pitch. `None` when the table already holds that offset, as it does
    /// when the same change has been made for another sounding of the note.
    pub fn pitch_update(&mut self, voice_id: VoiceId, cents: f64) -> Result<Option<KeyTableWrite>, KeyTableError> {
        let index = self.index_of(voice_id).ok_or(KeyTableError::VoiceUnknown)?;
        let voice = self.voices[index].expect("matched occupied voice");
        let cents = offset(cents)?;
        if !self.policy.held_notes_follow {
            return Err(KeyTableError::HeldNotesDoNotFollow);
        }
        if self.cents[usize::from(voice.channel)][usize::from(voice.key_number)] == cents {
            return Ok(None);
        }
        // One entry serves every note on this key of this channel. Other
        // soundings of this note move with it; another note there would be
        // moved against its will.
        let another_note = self.voices.iter().flatten().any(|held| {
            held.key_number == voice.key_number
                && held.channel == voice.channel
                && held.generators_from_re != voice.generators_from_re
        });
        if another_note {
            return Err(KeyTableError::EntryInUse);
        }
        self.cents[usize::from(voice.channel)][usize::from(voice.key_number)] = cents;
        Ok(Some(KeyTableWrite {
            channel: voice.channel,
            key_number: voice.key_number,
            cents,
        }))
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().flatten().count()
    }

    /// Forgets every sounding note. Nothing is sent, so the tables keep what
    /// they hold.
    pub fn reset(&mut self) {
        self.voices = [None; KEY_TABLE_VOICE_CAPACITY];
    }

    fn index_of(&self, voice_id: VoiceId) -> Option<usize> {
        self.voices
            .iter()
            .position(|entry| entry.is_some_and(|voice| voice.voice_id == voice_id))
    }
}

/// An offset as a table entry holds it.
fn offset(cents: f64) -> Result<f32, KeyTableError> {
    let narrowed = cents as f32;
    if narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(KeyTableError::CentsOutOfRange)
    }
}
