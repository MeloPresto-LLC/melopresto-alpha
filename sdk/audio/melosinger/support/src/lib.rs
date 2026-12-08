// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloSinger under MeloPresto Support: the singing instrument, told a
//! stated tuning state and each note's place on the lattice, computes each
//! pitch itself with the Kernel and sings the solfa syllable of the note's
//! note-class.
//!
//! A host states the tuning state once ([`StatedSinger::new`],
//! [`StatedSinger::prepare`]), then sends note starts and ends by lattice
//! place (nPer, nGen) with a strength, and changes of the state's tuning
//! (a key change moves the Reference Pitch) and of the Blue Axis position
//! while notes are held. This crate holds no pitch table and none of the
//! Kernel's arithmetic: every pitch is the sounding pitch of
//! `melo_api::note_start_event`, the record of the note starting under the
//! stated state, which is the note's pitch bent by the Blue Axis (`KERN-017`,
//! `DEP-006`). When the tuning or the Blue Axis position changes, every held
//! note is asked again and given its new pitch (`Singer::set_pitch`).
//!
//! It is the whole of the instrument that a platform wrapper needs: voices
//! (32), the legato handover, strength and release are MeloSinger's own
//! (`melosinger::Singer`), not copies of them. It has no platform code, no
//! wire format and no thread of its own.
//!
//! Threads. [`StatedSinger::new`] and [`StatedSinger::prepare`] take a whole
//! stated state with its temperament's data, ask for memory, and belong to a
//! control thread, with no audio running. Everything else is for the thread
//! that renders: it asks for no memory, takes no lock and waits for nothing
//! when the Kernel accepts what it is asked (`RT-001`; a test counts the
//! allocations). A place outside the note-class range, a place the
//! Kernel's note table does not hold, a strength that is not in (0, 1] and a
//! pitch MeloSinger cannot sing are refused there without asking for memory
//! either. One refusal is not free of it: a tuning or an expression the
//! Kernel itself refuses, for which the Kernel builds its error value.
//!
//! Refusals. A note that cannot be sung at the Kernel's pitch is not sung:
//! it is refused whole, with the reason, and nothing that sounds changes. A
//! tuning or a Blue Axis position the Kernel refuses is refused whole: the
//! stated state, the Blue Axis and every sounding note stay as they were. A
//! tuning the Kernel accepts under which a held note's pitch leaves what
//! MeloSinger sings is taken, because it is the host's stated state; that
//! note ends as at its note end, and the count of such notes is returned. A
//! change of tuning stated at a revision that is not newer than the state's
//! arrived late and is refused whole.
use melo_api::{ApiErrorCode, DtSnapshotDto, DtTuningDto, ExpressionSnapshotDto, TemperamentData};
use melosinger::{Refusal, Singer};

/// The voice compiled into the library, and the reading of its pages ahead
/// of the first note (`melosinger::touch_voice`), for a platform wrapper.
pub use melosinger::{touch_voice, voice_bytes};

/// The notes MeloSinger sings at once. The 33rd is not sung
/// ([`Refused::NoVoice`]), as the VST3 instrument does not sing it.
pub const VOICES: usize = 32;
/// The output level: the VST3 instrument's default volume.
pub const DEFAULT_LEVEL: f32 = 0.8;
/// The periods (nPer) asked of the Kernel for each note-class when a state
/// is prepared: `-PERIODS` to `PERIODS - 1`. A place outside them is refused
/// as a place the Kernel's note table does not hold.
const PERIODS: i32 = 32;

/// Why a note, a tuning or a Blue Axis position was refused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// `n_gen` is not a note-class (the Kernel's catalogue, -17 to +17).
    NotANoteClass { n_gen: i32 },
    /// The Kernel's note table (the 2032 table) does not hold the place.
    PlaceNotHeld { n_per: i32, n_gen: i32 },
    /// The pitch the Kernel gives the note lies outside what MeloSinger
    /// sings (`melosinger::LOWEST_HZ` to `melosinger::HIGHEST_HZ`).
    PitchOutOfRange { hz: f64 },
    /// The strength is not a number above 0 and at most 1.
    Strength,
    /// All 32 voices are sounding.
    NoVoice,
    /// No held note has this id.
    UnknownNote,
    /// The Kernel refused what it was asked, with its code.
    Kernel(ApiErrorCode),
    /// The Kernel's record of the note starting states no pitch.
    NoPitch,
    /// The note has a place on the lattice, so its pitch is the Kernel's:
    /// it takes no pitch from its host.
    OnTheLattice,
    /// A tuning was stated at revision `stated`, which is not newer than the
    /// revision the stated state stands at, `current`.
    StaleRevision { stated: u64, current: u64 },
}

/// A held note: what the Kernel is asked again when the state changes.
#[derive(Clone, Copy)]
struct Held {
    /// The host's name for the note.
    id: u16,
    /// The singer's name for it: its own for every note start, so that a
    /// host that names its next note as it named the last (a voice number)
    /// gets what the VST3 instrument gives two notes: the first note's
    /// release runs on, and the legato handover is judged between the two.
    voice: i32,
    n_per: i32,
    n_gen: i32,
    strength: f32,
    /// The pitch it is sung at, in hertz, as the Kernel last gave it, or,
    /// for a note with no place on the lattice, as its host gave it.
    hz: f64,
    /// Whether the note has a place on the lattice. One that has none came
    /// with a pitch alone: the Kernel is never asked about it.
    placed: bool,
}

/// MeloSinger singing under a stated tuning state.
pub struct StatedSinger {
    singer: Singer,
    rate: f64,
    state: DtSnapshotDto,
    temperament: TemperamentData,
    expression: ExpressionSnapshotDto,
    held: [Option<Held>; VOICES],
    /// The lowest note-class, and for each note-class from it the periods
    /// whose place the Kernel's note table holds (bit `n_per + PERIODS`).
    lowest_class: i32,
    places: [u64; 64],
    classes: usize,
    level: f32,
    /// The singer's name for the next note.
    next_voice: i32,
    /// Notes and changes refused since the state was prepared.
    refused: u64,
}

/// The expression a state starts with: the Blue Axis at its middle.
const AT_REST: ExpressionSnapshotDto = ExpressionSnapshotDto {
    arousal: 0.0,
    blue_axis: 0.0,
    motion_vibrato_intensity: 0.0,
    tremolo_intensity: 0.0,
};

/// The sounding pitch, in hertz, of the note at `(n_per, n_gen)` under
/// `state` with the Blue Axis as in `expression`: the Kernel's record of the
/// note starting. The only place a pitch comes from.
fn kernel_pitch(
    held: &Held,
    expression: &ExpressionSnapshotDto,
    state: &DtSnapshotDto,
    temperament: &TemperamentData,
) -> Result<f64, Refused> {
    melo_api::note_start_event(
        held.n_per,
        held.n_gen,
        held.strength,
        expression,
        state,
        temperament,
        0,
        u64::from(held.id) + 1,
    )
    .map_err(|error| Refused::Kernel(error.code()))?
    .sounding_pitch
    .map(|pitch| pitch.frequency_hz)
    .ok_or(Refused::NoPitch)
}

impl StatedSinger {
    /// A singer at `rate` hertz (22,050 to 192,000) under `state`, whose
    /// temperament's data is `temperament`. Control thread. Refused when
    /// the Kernel refuses the state, or the temperament is not the state's.
    pub fn new(
        rate: f64,
        state: DtSnapshotDto,
        temperament: TemperamentData,
    ) -> Result<Self, String> {
        if !rate.is_finite() || !(22050.0..=192000.0).contains(&rate) {
            return Err(format!(
                "sample rate {rate} is outside 22,050 to 192,000 Hz"
            ));
        }
        let mut singer = Self {
            singer: Singer::new(rate),
            rate,
            state: state.clone(),
            temperament: temperament.clone(),
            expression: AT_REST,
            held: [None; VOICES],
            lowest_class: 0,
            places: [0; 64],
            classes: 0,
            level: DEFAULT_LEVEL,
            next_voice: 0,
            refused: 0,
        };
        singer.prepare(state, temperament)?;
        Ok(singer)
    }

    /// Take a whole stated state, as a host sends one before the notes and
    /// again whenever it prepares another: every note ends at once, the Blue
    /// Axis returns to its middle, and the places the Kernel's note table
    /// holds are asked afresh. Control thread, with no audio running: it
    /// asks for memory. A state the Kernel refuses changes nothing. The
    /// state's revision must stay below `u64::MAX`, the last revision there
    /// is, because every later change of tuning must carry a newer one; a
    /// state at that revision is refused here.
    pub fn prepare(
        &mut self,
        state: DtSnapshotDto,
        temperament: TemperamentData,
    ) -> Result<(), String> {
        let state =
            melo_api::validate_realtime_snapshot(state).map_err(|error| error.to_string())?;
        // A change of tuning must carry a newer revision (`restate`), so a
        // state at the last revision there is could never be followed.
        if state.revision == u64::MAX {
            return Err(format!(
                "the stated state's revision is {}, the last there is; a revision must stay below it",
                u64::MAX
            ));
        }
        // The Reference Pitch itself must be a pitch of this state and temperament.
        melo_api::note_frequency(0, 0, &state, &temperament).map_err(|error| error.to_string())?;
        let catalogue = melo_api::canonical_note_class_catalog();
        let (Some(lowest), Some(highest)) = (catalogue.first(), catalogue.last()) else {
            return Err("the Kernel's note-class catalogue is empty".into());
        };
        let classes = (highest.0 - lowest.0 + 1) as usize;
        if classes > self.places.len() {
            return Err(format!(
                "the Kernel has {classes} note-classes; this singer holds 64"
            ));
        }
        let mut places = [0u64; 64];
        for (index, held) in places.iter_mut().enumerate().take(classes) {
            for n_per in -PERIODS..PERIODS {
                let place = Held {
                    id: 0,
                    voice: 0,
                    n_per,
                    n_gen: lowest.0 + index as i32,
                    strength: 1.0,
                    hz: 0.0,
                    placed: true,
                };
                if kernel_pitch(&place, &AT_REST, &state, &temperament).is_ok() {
                    *held |= 1 << (n_per + PERIODS);
                }
            }
        }
        self.singer.reset();
        self.held = [None; VOICES];
        self.expression = AT_REST;
        self.state = state;
        self.temperament = temperament;
        self.lowest_class = lowest.0;
        self.places = places;
        self.classes = classes;
        self.refused = 0;
        Ok(())
    }

    /// The stated state now.
    pub fn state(&self) -> &DtSnapshotDto {
        &self.state
    }

    /// The Blue Axis position and the other expression controls now.
    pub fn expression(&self) -> ExpressionSnapshotDto {
        self.expression
    }

    /// The sample rate, in hertz.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Notes and changes refused since the state was prepared.
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// How many notes are held (started and not ended).
    pub fn held_notes(&self) -> usize {
        self.held.iter().flatten().count()
    }

    /// The output level, 0 to 1 ([`DEFAULT_LEVEL`] at first).
    pub fn set_level(&mut self, level: f32) {
        if level.is_finite() {
            self.level = level.clamp(0.0, 1.0);
        }
    }

    fn refuse<T>(&mut self, why: Refused) -> Result<T, Refused> {
        self.refused += 1;
        Err(why)
    }

    /// Whether the Kernel's note table holds the place, as asked when the
    /// state was prepared.
    fn place(&self, n_per: i32, n_gen: i32) -> Result<(), Refused> {
        let class = n_gen.wrapping_sub(self.lowest_class);
        if class < 0 || class as usize >= self.classes {
            return Err(Refused::NotANoteClass { n_gen });
        }
        if !(-PERIODS..PERIODS).contains(&n_per)
            || self.places[class as usize] & (1 << (n_per + PERIODS)) == 0
        {
            return Err(Refused::PlaceNotHeld { n_per, n_gen });
        }
        Ok(())
    }

    /// Start note `id` at lattice place `(n_per, n_gen)` with `strength`
    /// (above 0, at most 1): it is sung at the pitch the Kernel gives the
    /// place under the stated state and the Blue Axis position, with the
    /// syllable of note-class `n_gen`. A note already held under `id` gives
    /// way to it: it ends as at its note end, or, when every voice is busy,
    /// the new note takes its voice at once, so that a note-button pressed
    /// again always sings. Returns the pitch sung, in hertz. A refused note
    /// is not sung and changes nothing that sounds. Render thread.
    pub fn note_start(
        &mut self,
        id: u16,
        n_per: i32,
        n_gen: i32,
        strength: f32,
    ) -> Result<f64, Refused> {
        if !strength.is_finite() || strength <= 0.0 || strength > 1.0 {
            return self.refuse(Refused::Strength);
        }
        if let Err(why) = self.place(n_per, n_gen) {
            return self.refuse(why);
        }
        let mut note = Held {
            id,
            voice: self.next_voice,
            n_per,
            n_gen,
            strength,
            hz: 0.0,
            placed: true,
        };
        note.hz = match kernel_pitch(&note, &self.expression, &self.state, &self.temperament) {
            Ok(hz) => hz,
            Err(why) => return self.refuse(why),
        };
        self.sing(note, n_gen)
    }

    /// Start note `id` at `hz` hertz with `strength`, for a note that comes
    /// with a pitch and no place on the lattice (from a host that sends
    /// plain MIDI or MPE (MIDI Polyphonic Expression) and not MeloPresto
    /// Support). It has no note-class, so it is sung as the VST3 instrument
    /// sings a note with none: on the fallback syllable, Do
    /// (`melosinger::singer_default_class`), at the pitch given. The Kernel
    /// is not asked about it: a change of the stated state or of the Blue
    /// Axis leaves it where it is, and its host moves it with `note_pitch`.
    /// Refused and silent when the pitch is not one MeloSinger sings.
    /// Returns the pitch sung. Render thread.
    pub fn note_start_at_pitch(&mut self, id: u16, hz: f64, strength: f32) -> Result<f64, Refused> {
        if !strength.is_finite() || strength <= 0.0 || strength > 1.0 {
            return self.refuse(Refused::Strength);
        }
        let note = Held {
            id,
            voice: self.next_voice,
            n_per: 0,
            n_gen: 0,
            strength,
            hz,
            placed: false,
        };
        self.sing(note, melosinger::singer_default_class())
    }

    /// The held note `id`, which has no place on the lattice, is sung at
    /// `hz` hertz from the next rendered sample (its host's bend). A pitch
    /// MeloSinger does not sing ends the note as at its note end, and is
    /// told. Render thread.
    pub fn note_pitch(&mut self, id: u16, hz: f64) -> Result<(), Refused> {
        let Some(slot) = self
            .held
            .iter()
            .position(|held| held.is_some_and(|held| held.id == id))
        else {
            return self.refuse(Refused::UnknownNote);
        };
        let Some(held) = &mut self.held[slot] else {
            return self.refuse(Refused::UnknownNote);
        };
        if held.placed {
            return self.refuse(Refused::OnTheLattice);
        }
        held.hz = hz;
        if self.singer.set_pitch(held.voice, hz).is_err() {
            // The singer has ended the note as at its note end.
            self.held[slot] = None;
            return self.refuse(Refused::PitchOutOfRange { hz });
        }
        Ok(())
    }

    /// Sing `note` at its pitch on the syllable of `class`, in a voice of
    /// its own; a note already held under its id gives way.
    fn sing(&mut self, mut note: Held, class: i32) -> Result<f64, Refused> {
        let (id, hz, strength) = (note.id, note.hz, note.strength);
        let again = self
            .held
            .iter()
            .position(|held| held.is_some_and(|held| held.id == id));
        let before = again.and_then(|slot| self.held[slot]);
        let sung = match (
            self.singer.on_pitch(note.voice, hz, class, strength),
            before,
        ) {
            // Every voice is busy and a note is held under this id: the new
            // note takes that note's voice, in its place.
            (Err(Refusal::NoVoice), Some(before)) => {
                note.voice = before.voice;
                self.singer.on_pitch(note.voice, hz, class, strength)
            }
            (sung, _) => sung,
        };
        match sung {
            Ok(()) => {}
            Err(Refusal::NoVoice) => return self.refuse(Refused::NoVoice),
            // A pitch that is not a positive number, with one out of range.
            Err(Refusal::OutOfRange) | Err(Refusal::Invalid) | Err(Refusal::UnknownNote) => {
                return self.refuse(Refused::PitchOutOfRange { hz })
            }
        }
        if note.voice == self.next_voice {
            self.next_voice = if note.voice == i32::MAX {
                0
            } else {
                note.voice + 1
            };
        }
        // A note already held under this id, in another voice, ends as at
        // its note end; a new id takes the first free place.
        if let Some(before) = before.filter(|before| before.voice != note.voice) {
            self.singer.off(before.voice, 0);
        }
        match again.or_else(|| self.held.iter().position(Option::is_none)) {
            Some(slot) => self.held[slot] = Some(note),
            // Not reached: the singer had a free voice, so fewer than 32
            // notes are held. Were it reached, the note must not sound unheld.
            None => {
                self.singer.off(note.voice, 0);
                return self.refuse(Refused::NoVoice);
            }
        }
        Ok(hz)
    }

    /// End note `id`: its release starts now. Render thread.
    pub fn note_end(&mut self, id: u16) -> Result<(), Refused> {
        let Some(slot) = self
            .held
            .iter()
            .position(|held| held.is_some_and(|held| held.id == id))
        else {
            return self.refuse(Refused::UnknownNote);
        };
        if let Some(held) = self.held[slot].take() {
            self.singer.off(held.voice, 0);
        }
        Ok(())
    }

    /// End every note at once, with no release. Render thread.
    pub fn all_notes_off(&mut self) {
        self.singer.reset();
        self.held = [None; VOICES];
    }

    /// Ask the Kernel for every held note's pitch under the state and the
    /// expression as they now stand, then sing each held note whose pitch
    /// has changed at its new pitch. A note whose pitch has not changed is
    /// told nothing, so it sounds exactly as if nothing had been stated: a
    /// held note that is not a Blue Note does not move when the Blue Axis
    /// does. Nothing is sung until every pitch is known, so a refusal by
    /// the Kernel leaves every note as it was. Returns how many held notes
    /// ended because their pitch left what MeloSinger sings.
    fn repitch(&mut self) -> Result<usize, Refused> {
        let mut pitches = [0.0f64; VOICES];
        for (slot, held) in self.held.iter().enumerate() {
            if let Some(held) = held {
                // A note with no place on the lattice stays where its host put it.
                pitches[slot] = if held.placed {
                    kernel_pitch(held, &self.expression, &self.state, &self.temperament)?
                } else {
                    held.hz
                };
            }
        }
        let mut ended = 0;
        for (slot, hz) in pitches.iter().enumerate() {
            let Some(held) = &mut self.held[slot] else {
                continue;
            };
            if *hz == held.hz {
                continue;
            }
            held.hz = *hz;
            if self.singer.set_pitch(held.voice, *hz).is_err() {
                // The singer has ended the note as at its note end.
                self.held[slot] = None;
                ended += 1;
            }
        }
        Ok(ended)
    }

    /// The stated state's tuning becomes `tuning`, at `revision`: a key
    /// change (a new Reference Pitch), or a new generator, period or Tone
    /// Diamond position. Every held note follows, from the next rendered
    /// sample. Returns how many held notes ended because their new pitch
    /// lies outside what MeloSinger sings. Every change of tuning raises the
    /// state's revision, so a `revision` that is not greater than the one
    /// the state stands at is a change that arrived late: it is refused. A
    /// tuning the Kernel refuses is refused too. A refusal is whole: the
    /// state, its revision and every note stay as they were. Render thread.
    pub fn restate(&mut self, tuning: DtTuningDto, revision: u64) -> Result<usize, Refused> {
        if revision <= self.state.revision {
            return self.refuse(Refused::StaleRevision {
                stated: revision,
                current: self.state.revision,
            });
        }
        let before = (self.state.tuning, self.state.revision);
        self.state.tuning = tuning;
        self.state.revision = revision;
        // The Reference Pitch's own note stands for a state with no note held.
        let reference = Held {
            id: 0,
            voice: 0,
            n_per: 0,
            n_gen: 0,
            strength: 1.0,
            hz: 0.0,
            placed: true,
        };
        let asked = kernel_pitch(&reference, &self.expression, &self.state, &self.temperament)
            .and_then(|_| self.repitch());
        if asked.is_err() {
            (self.state.tuning, self.state.revision) = before;
            self.refused += 1;
        }
        asked
    }

    /// The expression becomes `expression`: the Blue Axis position (-1 to
    /// +1) bends the held Blue Notes, and no other note. Returns how many
    /// held notes ended because their new pitch lies outside what MeloSinger
    /// sings. A position the Kernel refuses is refused whole. Render thread.
    pub fn express(&mut self, expression: ExpressionSnapshotDto) -> Result<usize, Refused> {
        let before = self.expression;
        self.expression = expression;
        let reference = Held {
            id: 0,
            voice: 0,
            n_per: 0,
            n_gen: 0,
            strength: 1.0,
            hz: 0.0,
            placed: true,
        };
        let asked = kernel_pitch(&reference, &self.expression, &self.state, &self.temperament)
            .and_then(|_| self.repitch());
        if asked.is_err() {
            self.expression = before;
            self.refused += 1;
        }
        asked
    }

    /// Render the next `out.len()` samples, one channel, into `out`. Render
    /// thread: no memory is asked for, no lock taken, nothing waited for.
    pub fn render(&mut self, out: &mut [f32]) {
        for sample in out {
            *sample = self.singer.sample() * self.level;
        }
    }
}
