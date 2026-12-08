// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The stated state a MeloPresto Support receiver is prepared from, carried
//! one way to a hosted plug-in.
//!
//! A MeloPresto Support receiver (`melo_api::NativeMidi2Port`) is prepared
//! from the whole stated state: the temperament definition and the tuning.
//! The specification carries the definition by MIDI-CI Property Exchange (a
//! two-way MIDI exchange); a hosted plug-in's `midi2` port is one-way. The
//! state therefore travels as one System Exclusive 8 (SysEx8) message on its
//! own stream, [`MELO_SUPPORT_STATE_STREAM`], ahead of the notes: the text
//! `MeloPresto state 1` and a line break, then the state as JSON. Stream 0
//! carries the native structures themselves (note starts, tuning updates,
//! expression), which the receiving port reads. Packing is
//! `melo_api::sysex8_encode_bytes`; unpacking is `melo_api::MidiSysex8Decoder`.

use melo_api::DtSnapshotDto;

/// The SysEx8 stream that carries the stated state.
pub const MELO_SUPPORT_STATE_STREAM: u8 = 1;

const HEADER: &[u8] = b"MeloPresto state 1\n";

/// The UMP (Universal MIDI Packet) words of the stated state `snapshot` in
/// `group`, in order: whole SysEx8 packets of four words each.
pub fn melo_support_state_words(snapshot: &DtSnapshotDto, group: u8) -> Result<Vec<u32>, String> {
    let mut payload = HEADER.to_vec();
    payload.extend_from_slice(&serde_json::to_vec(snapshot).map_err(|error| error.to_string())?);
    let packets = melo_api::sysex8_encode_bytes(&payload, group, MELO_SUPPORT_STATE_STREAM)
        .map_err(|error| error.to_string())?;
    Ok(packets
        .iter()
        .flat_map(|bytes| {
            bytes
                .chunks(4)
                .map(|word| u32::from_be_bytes([word[0], word[1], word[2], word[3]]))
        })
        .collect())
}

/// The stated state in one assembled SysEx8 payload of the state stream.
pub fn read_melo_support_state(payload: &[u8]) -> Result<DtSnapshotDto, String> {
    let Some(json) = payload.strip_prefix(HEADER) else {
        return Err(
            "a SysEx8 payload on the MeloPresto Support state stream that is not a stated state"
                .to_string(),
        );
    };
    let snapshot: DtSnapshotDto = serde_json::from_slice(json)
        .map_err(|error| format!("the stated state cannot be read: {error}"))?;
    melo_api::validate_realtime_snapshot(snapshot).map_err(|error| error.to_string())
}

/// The stated state of a MeloPresto Sound's own tuning, for a synthesizer
/// that was never prepared from a stated state, as MeloPresto Jammer's
/// Built-in synthesizer is in free play: the Kernel's syntonic definition
/// (version 1 supports only the syntonic temperament) at the sound's prime
/// limit, with the sound's numeric tuning. A receiver prepared from it sounds
/// as a synthesizer sounding that sound does. `tuning` is the sound's tuning
/// as `melo_api::read_melo_sound_json_str` reads it; its prime limit is the
/// code the sound file states. A sound of any other temperament is refused
/// with the reason.
pub fn melo_support_unprepared_state(
    tuning: &melo_api::MeloSoundTuningDto,
) -> Result<DtSnapshotDto, String> {
    let prime_limit = match tuning.prime_limit {
        0 => 5,
        1 => 7,
        2 => 11,
        code => {
            return Err(format!(
                "the sound states prime-limit code {code}, which names no prime limit"
            ))
        }
    };
    let numbers = melo_api::DtTuningDto {
        period_cents: f64::from(tuning.period_cents),
        generator_cents: f64::from(tuning.generator_cents),
        reference_tone_hz: f64::from(tuning.reference_tone),
        tone_diamond_x: tuning.tone_diamond.x,
        tone_diamond_y: tuning.tone_diamond.y,
    };
    let stated = melo_api::syntonic_realtime_snapshot(numbers, 1, prime_limit).map_err(|error| error.to_string())?;
    if !stated.definition.informative_name.eq_ignore_ascii_case(&tuning.temperament) {
        return Err(format!(
            "the sound names the temperament {}; version 1 supports only the {} temperament",
            tuning.temperament,
            stated.definition.informative_name.to_lowercase()
        ));
    }
    Ok(stated)
}
