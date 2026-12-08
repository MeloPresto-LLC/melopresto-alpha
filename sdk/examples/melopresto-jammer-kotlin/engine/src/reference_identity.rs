// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Which conventional pitch name the Reference Pitch carries now, so the app
//! can write the name of the pitch on each note-button while the jammist
//! changes key (`Specs/MeloPresto_Jammer_Spec.md` section 8.6).
//!
//! The stated tuning state holds the Reference Pitch (the pitch `Re0`
//! sounds) as a frequency. A frequency has no spelling: in 12-edo (the equal
//! division of the octave into 12 steps) F♯4 and G♭4 are one frequency. This module therefore carries
//! the name beside the frequency. A name is stated at each start (the Kernel's
//! default for a new staff, or the name a prepared state states), and every
//! accepted key change moves it by that change's lattice interval. The Kernel
//! spells every name (`melo_api::spelled_pitch_at_displacement_json`); this
//! module only remembers where the Reference Pitch is and writes the label
//! text. Showing the names is this app's choice, so nothing here is a Kernel
//! fact.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Bit 48 of the packed position: set while the Reference Pitch has a name.
const NAMED: u64 = 1 << 48;

/// Where the Reference Pitch is, relative to a stated one: `base` 0 is the
/// Reference Pitch stated at the last start and `base` n is that of prepared
/// state n − 1; `n_per` and `n_gen` are the whole periods and generators the
/// accepted key changes have added since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReferencePosition {
    pub(crate) base: u16,
    pub(crate) n_per: i16,
    pub(crate) n_gen: i16,
}

impl ReferencePosition {
    fn packed(self) -> u64 {
        NAMED
            | (u64::from(self.base) << 32)
            | (u64::from(self.n_per as u16) << 16)
            | u64::from(self.n_gen as u16)
    }

    fn unpacked(bits: u64) -> Option<Self> {
        (bits & NAMED != 0).then_some(Self {
            base: (bits >> 32) as u16,
            n_per: (bits >> 16) as u16 as i16,
            n_gen: bits as u16 as i16,
        })
    }
}

/// The Reference Pitch stated at the last start, before any key change.
const AT_THE_START: ReferencePosition = ReferencePosition {
    base: 0,
    n_per: 0,
    n_gen: 0,
};

/// A Reference Pitch as a preparer states it: a conventional pitch name and
/// the lattice interval from that name to the Reference Pitch, which is the
/// key changes made since the name was stated. The interval is kept apart
/// from the name because the Reference Pitch itself may have no name (more
/// than a double alteration) while notes near it still have one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StatedReference {
    /// A conventional pitch name as `melo-api` reads it:
    /// `{"step":"D","alter":0,"octave":4}`.
    pub(crate) name: String,
    pub(crate) n_per: i16,
    pub(crate) n_gen: i16,
}

#[derive(Debug, Default)]
struct StatedReferences {
    start: Option<StatedReference>,
    /// The Reference Pitch of each prepared state, in bank order.
    prepared: Vec<StatedReference>,
}

/// The Reference Pitch's name, kept in step with its frequency.
///
/// The audio thread calls [`Self::moved_by`], [`Self::prepared_state_selected`]
/// and [`Self::lost_its_name`]; each stores atomics and takes no lock. Every
/// other method runs on a control thread.
pub(crate) struct ReferenceIdentity {
    position: AtomicU64,
    /// The Reference Pitch frequency the position describes, as `f32` bits.
    frequency: AtomicU32,
    stated: Mutex<StatedReferences>,
}

impl ReferenceIdentity {
    /// The Kernel's Reference Pitch for a new staff (`Re0` = D4), which is the
    /// tuning free play starts in.
    pub(crate) fn new() -> Self {
        let start = new_staff_reference_name().map(|name| StatedReference {
            name,
            n_per: 0,
            n_gen: 0,
        });
        let identity = Self {
            position: AtomicU64::new(0),
            frequency: AtomicU32::new(f32::NAN.to_bits()),
            stated: Mutex::new(StatedReferences {
                start,
                prepared: Vec::new(),
            }),
        };
        identity.restarted(f32::NAN);
        identity
    }

    fn stated(&self) -> MutexGuard<'_, StatedReferences> {
        self.stated.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The output stream started with the stated state at its start tuning
    /// again, the Reference Pitch at `frequency_hz`.
    pub(crate) fn restarted(&self, frequency_hz: f32) {
        let position = self
            .stated()
            .start
            .as_ref()
            .map_or(0, |_| AT_THE_START.packed());
        self.frequency
            .store(frequency_hz.to_bits(), Ordering::Release);
        self.position.store(position, Ordering::Release);
    }

    /// A snapshot was prepared: the start now sounds the Reference Pitch at
    /// `frequency_hz`, and prepared state i has the Reference Pitch
    /// `prepared[i]`.
    ///
    /// `stated_start` is the start's Reference Pitch when the preparer states
    /// one. When it states none, the name in use is kept if the start sounds
    /// the same Reference Pitch frequency as now, because an unchanged pitch
    /// keeps its name; otherwise the Reference Pitch has no name until a
    /// prepared state is selected.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn prepared(
        &self,
        stated_start: Option<StatedReference>,
        prepared: Vec<StatedReference>,
        frequency_hz: f32,
    ) -> Result<(), String> {
        for reference in stated_start.iter().chain(&prepared) {
            melo_api::spelled_pitch_at_displacement_json(&reference.name, 0, 0)?;
        }
        let mut stated = self.stated();
        let start = match stated_start {
            Some(reference) => Some(reference),
            None => self
                .position()
                .filter(|_| self.frequency.load(Ordering::Acquire) == frequency_hz.to_bits())
                .and_then(|position| {
                    let base = stated.base(position.base)?;
                    Some(StatedReference {
                        name: base.name.clone(),
                        n_per: base.n_per.checked_add(position.n_per)?,
                        n_gen: base.n_gen.checked_add(position.n_gen)?,
                    })
                }),
        };
        *stated = StatedReferences { start, prepared };
        drop(stated);
        self.restarted(frequency_hz);
        Ok(())
    }

    /// The stated state took a key change by this lattice interval, and the
    /// Reference Pitch is now at `frequency_hz`.
    pub(crate) fn moved_by(&self, n_per: i16, n_gen: i16, frequency_hz: f32) {
        let moved = self.position().and_then(|position| {
            Some(ReferencePosition {
                base: position.base,
                n_per: position.n_per.checked_add(n_per)?,
                n_gen: position.n_gen.checked_add(n_gen)?,
            })
        });
        self.frequency
            .store(frequency_hz.to_bits(), Ordering::Release);
        self.position.store(
            moved.map_or(0, ReferencePosition::packed),
            Ordering::Release,
        );
    }

    /// The stated state took prepared state `index`, and the Reference Pitch
    /// is now at `frequency_hz`.
    pub(crate) fn prepared_state_selected(&self, index: u16, frequency_hz: f32) {
        let position = index.checked_add(1).map(|base| ReferencePosition {
            base,
            n_per: 0,
            n_gen: 0,
        });
        self.frequency
            .store(frequency_hz.to_bits(), Ordering::Release);
        self.position.store(
            position.map_or(0, ReferencePosition::packed),
            Ordering::Release,
        );
    }

    /// The Reference Pitch was set to `frequency_hz` by something that states
    /// no name for it.
    #[cfg_attr(not(feature = "jammer-debug-param-bridge"), allow(dead_code))]
    pub(crate) fn lost_its_name(&self, frequency_hz: f32) {
        self.frequency
            .store(frequency_hz.to_bits(), Ordering::Release);
        self.position.store(0, Ordering::Release);
    }

    pub(crate) fn position(&self) -> Option<ReferencePosition> {
        ReferencePosition::unpacked(self.position.load(Ordering::Acquire))
    }

    /// The label of the pitch each note sounds now, such as `F♯4`, in the
    /// order of `notes` (each a lattice position `(nPer, nGen)`).
    ///
    /// A note has no label when the Reference Pitch has no name, when the
    /// Kernel has no note at that position, or when no conventional pitch name
    /// spells the pitch (the Kernel spells at most a double alteration).
    pub(crate) fn note_pitch_labels(&self, notes: &[(i32, i32)]) -> Vec<Option<String>> {
        let Some(position) = self.position() else {
            return vec![None; notes.len()];
        };
        let stated = self.stated();
        let Some(base) = stated.base(position.base) else {
            return vec![None; notes.len()];
        };
        // From the stated name to the Reference Pitch now.
        let reference_n_per = i32::from(base.n_per) + i32::from(position.n_per);
        let reference_n_gen = i32::from(base.n_gen) + i32::from(position.n_gen);
        notes
            .iter()
            .map(|&(n_per, n_gen)| {
                melo_api::note_for_lattice_json(n_per, n_gen).ok()?;
                let spelled = melo_api::spelled_pitch_at_displacement_json(
                    &base.name,
                    reference_n_per.checked_add(n_per)?,
                    reference_n_gen.checked_add(n_gen)?,
                )
                .ok()?;
                pitch_label(&spelled)
            })
            .collect()
    }
}

impl StatedReferences {
    fn base(&self, base: u16) -> Option<&StatedReference> {
        match base.checked_sub(1) {
            None => self.start.as_ref(),
            Some(index) => self.prepared.get(usize::from(index)),
        }
    }
}

/// The conventional pitch name the Kernel gives `Re0` on a new staff.
pub(crate) fn new_staff_reference_name() -> Option<String> {
    let timeline: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_default_reference_timeline_v1_json().ok()?)
            .ok()?;
    let name = timeline.get("initial")?.to_string();
    melo_api::spelled_pitch_at_displacement_json(&name, 0, 0).ok()?;
    Some(name)
}

/// The label text of a conventional pitch name: its letter, its accidental
/// sign and its octave number, as the Kernel writes a staff's tonic label
/// (`C4`, `E♭3`, `F♯4`).
fn pitch_label(spelled_json: &str) -> Option<String> {
    let spelled: serde_json::Value = serde_json::from_str(spelled_json).ok()?;
    let step = spelled.get("step")?.as_str()?;
    let accidental = match spelled.get("alter")?.as_i64()? {
        0 => "",
        1 => "♯",
        2 => "𝄪",
        -1 => "♭",
        -2 => "𝄫",
        _ => return None,
    };
    let octave = spelled.get("octave")?.as_i64()?;
    Some(format!("{step}{accidental}{octave}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const D4_HZ: f32 = 293.664_77;

    fn name(step: &str, alter: i32, octave: i32) -> String {
        format!(r#"{{"step":"{step}","alter":{alter},"octave":{octave}}}"#)
    }

    /// A stated Reference Pitch that is exactly a named pitch.
    fn stated(step: &str, alter: i32, octave: i32) -> StatedReference {
        StatedReference {
            name: name(step, alter, octave),
            n_per: 0,
            n_gen: 0,
        }
    }

    fn position_of(note_class: &str, octave: i32) -> (i32, i32) {
        let class = melo_api::canonical_note_class_catalog()
            .into_iter()
            .find(|(_, name)| name == note_class)
            .unwrap()
            .0;
        let note: serde_json::Value =
            serde_json::from_str(&melo_api::note_for_class_octave_json(class, octave).unwrap())
                .unwrap();
        (
            note["nPer"].as_i64().unwrap() as i32,
            note["nGen"].as_i64().unwrap() as i32,
        )
    }

    fn labels(identity: &ReferenceIdentity, notes: &[(i32, i32)]) -> Vec<Option<String>> {
        identity.note_pitch_labels(notes)
    }

    fn label(identity: &ReferenceIdentity, note: (i32, i32)) -> Option<String> {
        labels(identity, &[note]).remove(0)
    }

    #[test]
    fn a_new_instrument_names_the_white_notes_of_c_major() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        let names: Vec<_> = ["Do", "Re", "Mi", "Fa", "So", "La", "Ti"]
            .into_iter()
            .map(|class| label(&identity, position_of(class, 0)).unwrap())
            .collect();
        assert_eq!(
            label(&identity, (0, 0)).as_deref(),
            Some("D4"),
            "Re0 sounds the Kernel's new-staff Reference Pitch"
        );
        // Every letter appears once, and Do carries C.
        let mut letters: Vec<_> = names
            .iter()
            .map(|name| name.chars().next().unwrap())
            .collect();
        letters.sort_unstable();
        assert_eq!(letters, ['A', 'B', 'C', 'D', 'E', 'F', 'G']);
        assert!(
            names[0].starts_with('C') && names.iter().all(|name| name.chars().count() == 2),
            "{names:?}"
        );
    }

    #[test]
    fn an_accepted_key_change_moves_every_name_by_its_interval() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        let do0 = position_of("Do", 0);
        let so0 = position_of("So", 0);
        let before_on_so = label(&identity, so0).unwrap();
        // Shift, Do0, So0: the pitch that was on So0 moves to Do0.
        identity.moved_by((so0.0 - do0.0) as i16, (so0.1 - do0.1) as i16, 440.0);
        assert_eq!(label(&identity, do0).unwrap(), before_on_so);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
        // The seventh note of G major is F sharp.
        assert_eq!(
            label(&identity, position_of("Ti", 0))
                .unwrap()
                .chars()
                .take(2)
                .collect::<String>(),
            "F♯"
        );
        // A second change adds to the first; going back restores the start.
        identity.moved_by((do0.0 - so0.0) as i16, (do0.1 - so0.1) as i16, D4_HZ);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("D4"));
    }

    #[test]
    fn the_label_is_written_as_the_kernel_writes_a_tonic_label() {
        let configuration = melo_api::melo_staff_default_configuration_v3_json().unwrap();
        let start = r#"{"numerator":0,"denominator":1}"#;
        for (step, alter, octave) in [
            ("D", 0, 4),
            ("E", -1, 3),
            ("F", 1, 4),
            ("C", 2, 5),
            ("B", -2, 2),
            ("C", 0, -1),
        ] {
            let mut reference: serde_json::Value = serde_json::from_str(
                &melo_api::melo_staff_default_reference_timeline_v1_json().unwrap(),
            )
            .unwrap();
            reference["initial"] = serde_json::from_str(&name(step, alter, octave)).unwrap();
            let request = melo_api::melo_staff_request_v3_json(
                &format!(r#"[{{"at":{start},"configuration":{configuration}}}]"#),
                &reference.to_string(),
                start,
            )
            .unwrap_or_else(|error| {
                panic!("the Kernel refused a staff whose Re0 is {step} {alter} {octave}: {error:?}")
            });
            let tonic: serde_json::Value = serde_json::from_str(
                &melo_api::melo_staff_state_v1_tonic_pitch_label_json(&request).unwrap(),
            )
            .unwrap();
            let identity = ReferenceIdentity::new();
            identity
                .prepared(Some(stated(step, alter, octave)), Vec::new(), 100.0)
                .unwrap();
            let note = (
                tonic["nPer"].as_i64().unwrap() as i32,
                tonic["nGen"].as_i64().unwrap() as i32,
            );
            assert_eq!(
                label(&identity, note).as_deref(),
                tonic["label"].as_str(),
                "Re0 = {step} {alter} {octave}"
            );
        }
    }

    #[test]
    fn a_pitch_no_name_spells_has_no_label() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        // From D, seventeen fifths up is B double-sharp and seventeen down is
        // F double-flat: every note-class has a name.
        assert!(label(&identity, (-9, 17)).unwrap().starts_with("B𝄪"));
        assert!(label(&identity, (10, -17)).unwrap().starts_with("F𝄫"));
        // One fifth sharper, the sharpest note-class would need three sharps.
        identity.moved_by(0, 1, 440.0);
        assert_eq!(label(&identity, (-9, 17)), None);
        assert!(label(&identity, (10, -17)).is_some());
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
    }

    #[test]
    fn a_position_that_is_not_a_note_has_no_label() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        assert!(melo_api::note_for_lattice_json(0, 18).is_err());
        assert_eq!(
            labels(&identity, &[(0, 18), (0, 0)]),
            [None, Some("D4".into())]
        );
    }

    #[test]
    fn a_prepared_state_states_its_own_name() {
        let identity = ReferenceIdentity::new();
        identity
            .prepared(
                Some(stated("E", 0, 4)),
                vec![stated("E", 0, 4), stated("G", -1, 4)],
                329.627_56,
            )
            .unwrap();
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("E4"));
        identity.moved_by(0, 1, 493.883_3);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("B4"));
        // Selecting a prepared state takes that state's name, whatever key
        // changes came before.
        identity.prepared_state_selected(1, 369.994_42);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("G♭4"));
        // A restart returns to the start the preparer stated.
        identity.restarted(329.627_56);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("E4"));
        // A state outside the bank has no name.
        identity.prepared_state_selected(2, 100.0);
        assert_eq!(label(&identity, (0, 0)), None);
    }

    #[test]
    fn a_stated_reference_is_a_name_and_the_key_changes_made_since() {
        let identity = ReferenceIdentity::new();
        // The start is D4 moved one generator up; the prepared state is D4
        // moved nineteen generators up, which no pitch name spells.
        let moved = |n_per, n_gen| StatedReference {
            n_per,
            n_gen,
            ..stated("D", 0, 4)
        };
        identity
            .prepared(Some(moved(0, 1)), vec![moved(-10, 19)], 440.0)
            .unwrap();
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
        identity.restarted(440.0);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
        identity.prepared_state_selected(0, 500.0);
        // Re0 itself has no name there, but a note seven generators flat of it does.
        assert_eq!(label(&identity, (0, 0)), None);
        assert!(label(&identity, (4, -7)).is_some_and(|name| name.starts_with("C𝄪")));
        // A key change from there adds to the stated intervals.
        identity.moved_by(1, -2, 450.0);
        assert!(label(&identity, (0, 0)).is_some_and(|name| name.starts_with("B𝄪")));
    }

    #[test]
    fn a_start_without_a_stated_name_keeps_the_name_of_an_unchanged_pitch() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        identity.moved_by(0, 1, 440.0);
        // The game hands the phone back its own state: same frequency, no name.
        identity
            .prepared(None, vec![stated("D", 0, 4)], 440.0)
            .unwrap();
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
        // The name survives the restart that follows a preparation.
        identity.restarted(440.0);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("A4"));
        // A different frequency with no stated name has no name...
        identity
            .prepared(None, vec![stated("D", 0, 4)], 415.3)
            .unwrap();
        assert_eq!(labels(&identity, &[(0, 0), (0, 1)]), [None, None]);
        // ...and a key change from an unnamed pitch stays unnamed...
        identity.moved_by(0, 1, 622.25);
        assert_eq!(label(&identity, (0, 0)), None);
        // ...until a prepared state, which states its name, is selected.
        identity.prepared_state_selected(0, D4_HZ);
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("D4"));
    }

    #[test]
    fn a_frequency_set_without_a_name_has_no_name() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        identity.lost_its_name(300.0);
        assert_eq!(label(&identity, (0, 0)), None);
    }

    #[test]
    fn a_stated_name_that_is_not_a_pitch_name_is_refused_and_changes_nothing() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        assert!(identity
            .prepared(
                Some(StatedReference {
                    name: r#"{"step":"H","alter":0,"octave":4}"#.into(),
                    n_per: 0,
                    n_gen: 0,
                }),
                Vec::new(),
                100.0
            )
            .is_err());
        assert!(identity
            .prepared(
                None,
                vec![StatedReference {
                    name: "not json".into(),
                    n_per: 0,
                    n_gen: 0,
                }],
                100.0,
            )
            .is_err());
        assert_eq!(label(&identity, (0, 0)).as_deref(), Some("D4"));
    }

    #[test]
    fn key_changes_past_the_counted_range_lose_the_name_instead_of_wrapping() {
        let identity = ReferenceIdentity::new();
        identity.restarted(D4_HZ);
        identity.moved_by(i16::MAX, 0, 1.0);
        assert!(identity.position().is_some());
        identity.moved_by(1, 0, 1.0);
        assert_eq!(identity.position(), None);
    }

    #[test]
    fn the_packed_position_round_trips_negative_intervals() {
        for position in [
            ReferencePosition {
                base: 0,
                n_per: 0,
                n_gen: 0,
            },
            ReferencePosition {
                base: 256,
                n_per: -3,
                n_gen: 17,
            },
            ReferencePosition {
                base: u16::MAX,
                n_per: i16::MIN,
                n_gen: i16::MAX,
            },
        ] {
            assert_eq!(
                ReferencePosition::unpacked(position.packed()),
                Some(position)
            );
        }
        assert_eq!(ReferencePosition::unpacked(0), None);
    }
}
