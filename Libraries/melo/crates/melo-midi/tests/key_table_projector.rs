// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The key-table projector: pitch reaches a receiver through a tuning table
//! per MIDI channel, and each note goes on the channel of its accidental
//! class. The receivers that read such tables are clients of MTS-ESP,
//! ODDSound's shared tuning table, which one master program sets.

use melo_midi::{
    AccidentalBank, KeyTableError, KeyTablePolicy, KeyTableProjector, KeyTableSharing, KeyTableWrite, KEY_TABLE_CHANNELS,
    KEY_TABLE_VOICE_CAPACITY,
};
use melo_realtime_export::VoiceId;

fn voice(token: u64) -> VoiceId {
    VoiceId::new(token).expect("non-zero voice token")
}

fn projector(sharing: KeyTableSharing) -> KeyTableProjector {
    KeyTableProjector::new(KeyTablePolicy { sharing, held_notes_follow: true })
}

fn write(channel: u8, key_number: u8, cents: f32) -> Option<KeyTableWrite> {
    Some(KeyTableWrite { channel, key_number, cents })
}

#[test]
fn each_accidental_class_has_its_channel_in_the_owners_order() {
    // Natural notes, single flats, single sharps, double flats, double sharps.
    let order = [
        AccidentalBank::Natural,
        AccidentalBank::Flat,
        AccidentalBank::Sharp,
        AccidentalBank::DoubleFlat,
        AccidentalBank::DoubleSharp,
    ];
    assert_eq!(order.len(), KEY_TABLE_CHANNELS);
    let mut projector = projector(KeyTableSharing::Apart);
    for (index, bank) in order.into_iter().enumerate() {
        let start = projector.note_on(voice(index as u64 + 1), 60 + index as u8, 5.0, 0, bank).expect("note on");
        assert_eq!(usize::from(start.channel), index, "{bank:?}");
        assert_eq!(start.write, write(index as u8, 60 + index as u8, 5.0));
        assert_eq!(start.sounds_as, voice(index as u64 + 1), "the note is sent a note-on of its own");
    }
}

#[test]
fn a_key_is_set_only_when_its_table_does_not_hold_the_offset() {
    let mut projector = projector(KeyTableSharing::Apart);
    // Every table starts at 12-TET, so a note at its key's 12-TET pitch needs no write.
    assert_eq!(projector.note_on(voice(1), 62, 0.0, 0, AccidentalBank::Natural).unwrap().write, None);
    assert_eq!(projector.note_on(voice(2), 68, -20.5, 6, AccidentalBank::Sharp).unwrap().write, write(2, 68, -20.5));
    // The flat on the same key number is another channel's entry.
    assert_eq!(projector.note_on(voice(3), 68, 20.5, -6, AccidentalBank::Flat).unwrap().write, write(1, 68, 20.5));
    projector.note_off(voice(2)).unwrap();
    // The entry keeps what it was sent after its note has ended.
    assert_eq!(projector.note_on(voice(4), 68, -20.5, 6, AccidentalBank::Sharp).unwrap().write, None);
    projector.note_off(voice(4)).unwrap();
    assert_eq!(projector.note_on(voice(5), 68, 0.0, 6, AccidentalBank::Sharp).unwrap().write, write(2, 68, 0.0));
}

#[test]
fn a_second_offset_for_a_sounding_key_of_one_channel_is_refused() {
    let mut projector = projector(KeyTableSharing::Apart);
    projector.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(projector.note_on(voice(2), 68, 41.0, 6, AccidentalBank::Sharp), Err(KeyTableError::EntryInUse));
    assert_eq!(projector.active_voice_count(), 1, "the refused note changed nothing");
    let end = projector.note_off(voice(1)).unwrap();
    assert_eq!((end.channel, end.key_number, end.sounds_as, end.released), (2, 68, voice(1), true));
    assert_eq!(projector.note_on(voice(2), 68, 41.0, 6, AccidentalBank::Sharp).unwrap().write, write(2, 68, 41.0));
}

#[test]
fn a_second_note_at_the_same_offset_follows_how_the_receiver_tells_notes_apart() {
    // Apart: each note is sent a note-on of its own.
    let mut apart = projector(KeyTableSharing::Apart);
    apart.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    let second = apart.note_on(voice(2), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!((second.write, second.sounds_as), (None, voice(2)));
    assert!(apart.note_off(voice(1)).unwrap().released);

    // By channel and key: the second joins the first, and the key is released when the last ends.
    let mut by_channel = projector(KeyTableSharing::ChannelAndKey);
    by_channel.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    let joined = by_channel.note_on(voice(2), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!((joined.channel, joined.write, joined.sounds_as), (2, None, voice(1)));
    // The flat on the same key is another channel's note, so it sounds apart.
    assert_eq!(by_channel.note_on(voice(3), 68, 20.5, -6, AccidentalBank::Flat).unwrap().sounds_as, voice(3));
    let first = by_channel.note_off(voice(1)).unwrap();
    assert_eq!((first.sounds_as, first.released), (voice(1), false), "the second note still sounds through that note-on");
    let last = by_channel.note_off(voice(2)).unwrap();
    assert_eq!((last.channel, last.sounds_as, last.released), (2, voice(1), true));

    // By key alone: a key sounds once, whatever the channel.
    let mut by_key = projector(KeyTableSharing::Key);
    by_key.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(by_key.note_on(voice(2), 68, 20.5, -6, AccidentalBank::Flat), Err(KeyTableError::EntryInUse), "the key sounds at another offset");
    let joined = by_key.note_on(voice(3), 68, -20.5, -6, AccidentalBank::Flat).unwrap();
    assert_eq!((joined.channel, joined.write, joined.sounds_as), (2, None, voice(1)), "the same pitch joins the sounding key on its channel");
}

#[test]
fn a_held_note_is_moved_by_a_table_write() {
    let mut projector = projector(KeyTableSharing::Apart);
    projector.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(projector.pitch_update(voice(1), -14.0), Ok(write(2, 68, -14.0)));
    assert_eq!(projector.pitch_update(voice(1), -14.0), Ok(None), "the key is already at that offset");
    // A later note at the offset the key now has needs no write.
    projector.note_off(voice(1)).unwrap();
    assert_eq!(projector.note_on(voice(2), 68, -14.0, 6, AccidentalBank::Sharp).unwrap().write, None);

    // A receiver whose held notes do not follow the table is not sent a change.
    let mut fixed = KeyTableProjector::new(KeyTablePolicy { sharing: KeyTableSharing::Apart, held_notes_follow: false });
    fixed.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(fixed.pitch_update(voice(1), 5.0), Err(KeyTableError::HeldNotesDoNotFollow));
}

#[test]
fn the_same_note_sounded_twice_moves_with_one_table_write() {
    // Two notes with the same generators from Re on one key of one channel are one note sounded
    // twice, and a change of tuning moves both by the same amount.
    let mut apart = projector(KeyTableSharing::Apart);
    apart.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    apart.note_on(voice(2), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(apart.pitch_update(voice(1), 5.0), Ok(write(2, 68, 5.0)), "the first change writes the entry");
    assert_eq!(apart.pitch_update(voice(2), 5.0), Ok(None), "the same change for the other finds the entry there");
    assert_eq!(apart.pitch_update(voice(2), 5.0), Ok(None));

    // The same at a receiver where the second sounding joined the first.
    let mut joined = projector(KeyTableSharing::ChannelAndKey);
    joined.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(joined.note_on(voice(2), 68, -20.5, 6, AccidentalBank::Sharp).unwrap().sounds_as, voice(1));
    assert_eq!(joined.pitch_update(voice(2), 5.0), Ok(write(2, 68, 5.0)));
    assert_eq!(joined.pitch_update(voice(1), 5.0), Ok(None));
    // Three soundings move as two do.
    joined.note_on(voice(3), 68, 5.0, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(joined.pitch_update(voice(3), -1.0), Ok(write(2, 68, -1.0)));
}

#[test]
fn a_held_note_does_not_move_while_another_note_sounds_on_its_key_of_its_channel() {
    let mut projector = projector(KeyTableSharing::Apart);
    projector.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    // Another note, five generators above Re, on the same key of the same channel at the same offset.
    projector.note_on(voice(2), 68, -20.5, 5, AccidentalBank::Sharp).unwrap();
    assert_eq!(projector.pitch_update(voice(1), 5.0), Err(KeyTableError::EntryInUse));
    assert_eq!(projector.pitch_update(voice(2), 5.0), Err(KeyTableError::EntryInUse));
    assert_eq!(projector.pitch_update(voice(1), -20.5), Ok(None), "asking for the offset the key has asks for nothing");
    // A second sounding of the first note does not free it: the other note still holds the entry.
    projector.note_on(voice(3), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    assert_eq!(projector.pitch_update(voice(3), 5.0), Err(KeyTableError::EntryInUse));
    projector.note_off(voice(2)).unwrap();
    assert_eq!(projector.pitch_update(voice(1), 5.0), Ok(write(2, 68, 5.0)));
    assert_eq!(projector.pitch_update(voice(3), 5.0), Ok(None));

    // At a receiver that sounds a key once whatever the channel, a flat joined to a sharp at one pitch is another note.
    let mut by_key = self::projector(KeyTableSharing::Key);
    by_key.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    by_key.note_on(voice(2), 68, -20.5, -6, AccidentalBank::Flat).unwrap();
    assert_eq!(by_key.pitch_update(voice(1), 5.0), Err(KeyTableError::EntryInUse));
}

#[test]
fn a_reset_forgets_what_sounds_and_keeps_what_the_tables_hold() {
    let mut projector = projector(KeyTableSharing::Apart);
    projector.note_on(voice(1), 68, -20.5, 6, AccidentalBank::Sharp).unwrap();
    projector.reset();
    assert_eq!(projector.active_voice_count(), 0);
    // Nothing sounds on the key, so another offset is accepted and written.
    assert_eq!(projector.note_on(voice(2), 68, 41.0, 6, AccidentalBank::Sharp).unwrap().write, write(2, 68, 41.0));
    projector.reset();
    // A reset sends nothing, so the receiver's table still holds 41 cents there.
    assert_eq!(projector.note_on(voice(3), 68, 41.0, 6, AccidentalBank::Sharp).unwrap().write, None);
}

#[test]
fn faults_are_named_and_change_nothing() {
    let mut projector = projector(KeyTableSharing::Apart);
    assert_eq!(projector.note_on(voice(1), 128, 0.0, 0, AccidentalBank::Natural), Err(KeyTableError::KeyNumberOutOfRange));
    assert_eq!(projector.note_on(voice(1), 60, f64::NAN, 0, AccidentalBank::Natural), Err(KeyTableError::CentsOutOfRange));
    assert_eq!(projector.note_off(voice(1)).map(|_| ()), Err(KeyTableError::VoiceUnknown));
    assert_eq!(projector.pitch_update(voice(1), 1.0), Err(KeyTableError::VoiceUnknown));
    projector.note_on(voice(1), 60, 0.0, 0, AccidentalBank::Natural).unwrap();
    assert_eq!(projector.note_on(voice(1), 61, 0.0, 0, AccidentalBank::Natural), Err(KeyTableError::VoiceAlreadySounding));
    assert_eq!(projector.pitch_update(voice(1), f64::INFINITY), Err(KeyTableError::CentsOutOfRange));
    for token in 2..=KEY_TABLE_VOICE_CAPACITY as u64 {
        projector.note_on(voice(token), (token % 128) as u8, 0.0, -6, AccidentalBank::Flat).unwrap();
    }
    assert_eq!(
        projector.note_on(voice(1000), 60, 0.0, 13, AccidentalBank::DoubleSharp),
        Err(KeyTableError::VoiceCapacityExhausted)
    );
    assert_eq!(projector.active_voice_count(), KEY_TABLE_VOICE_CAPACITY);
}
