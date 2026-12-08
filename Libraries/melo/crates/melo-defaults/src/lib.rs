// SPDX-License-Identifier: MPL-2.0
//! The universal defaults of the MeloPresto Music System (`KERN-009`).
//!
//! A universal default is a value an app would otherwise choose for itself and
//! that every certified app must choose alike. Each one is declared here, once.
//! Kernel mechanisms take explicit values; a caller that wants the universal
//! default reads this table. This crate depends on nothing, so every Kernel
//! crate can read it. An app reads the whole table through
//! `melo_api::universal_defaults_json`; an entry added here is added to that
//! reply in the same change.
//!
//! The crate also holds, apart from that table, the definitions of the four
//! expression controls ([`expression_controls`], `KERN-010`). A definition is
//! not a universal default: it states a control's range and the value at which
//! the control changes nothing, which every Kernel crate that reads or checks
//! the control needs. `melo_api::universal_defaults_json` does not list them.
//!
//! Not in this table, because they are not defaults:
//! - The period of a MeloPresto Staff (1200 cents) is a fact of the staff.
//! - A key change has no default interval; it is stated for each key change.
//! - The span of a staff on an open SATB (soprano, alto, tenor, bass) score is
//!   the range of its voice, which the staff crate derives from the part's
//!   declared range.
#![no_std]

/// The fingertip width, in millimetres, that an instrument uses until a player
/// has set their own.
pub const FINGERTIP_WIDTH_MM: f64 = 18.0;
/// The narrowest fingertip width, in millimetres, an instrument can be laid out for.
pub const FINGERTIP_WIDTH_MIN_MM: f64 = 8.0;
/// The widest fingertip width, in millimetres, an instrument can be laid out for.
pub const FINGERTIP_WIDTH_MAX_MM: f64 = 30.0;

/// Concert pitch: the frequency of A4 in hertz, by which a conventional pitch
/// name is given a frequency.
pub const CONCERT_PITCH_A4_HZ: f64 = 440.0;

/// A conventional pitch name: a letter, an alteration in chromatic steps
/// (0 is natural) and an octave number (Middle C is C4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConventionalPitchName {
    pub step: char,
    pub alter: i32,
    pub octave: i32,
}

/// The Reference Pitch of a new staff: the pitch Re0 sounds, D4.
pub const NEW_STAFF_REFERENCE_PITCH: ConventionalPitchName = ConventionalPitchName {
    step: 'D',
    alter: 0,
    octave: 4,
};

/// The generator of a new staff, in cents.
pub const NEW_STAFF_GENERATOR_CENTS: f64 = 700.0;

/// Initial engraving choice before a melody is supplied. This default places
/// no limit on the notes or the eventual tonic-ambit estimate.
pub const NEW_STAFF_TONIC_AMBIT: &str = "tonic-bounded";

/// The definitions of the four expression controls (`KERN-010`): Arousal, the
/// dynamics control, vibrato intensity and tremolo intensity. Each states the
/// control's identifier, its range and the value at which it changes nothing.
/// How an instrument turns a value into sound is the instrument's own, stated
/// in each MeloPresto Sound. These are definitions, not universal defaults,
/// so they are kept in this module and not in the table above.
pub mod expression_controls {
    /// The definition of one expression control: its identifier, its range
    /// and the value at which it changes nothing.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct ExpressionControl {
        pub id: &'static str,
        pub min: f32,
        pub max: f32,
        /// The value that changes nothing.
        pub neutral: f32,
    }

    /// One control that takes a sound from cooing (-1) through normal (0) to
    /// chaos (+1).
    pub const AROUSAL_CONTROL: ExpressionControl = ExpressionControl {
        id: "expression_axis.arousal",
        min: -1.0,
        max: 1.0,
        neutral: 0.0,
    };

    /// One value that moves loudness, brightness and attack hardness together;
    /// a note's onset loudness is the value at the moment the note starts.
    pub const DYNAMICS_CONTROL: ExpressionControl = ExpressionControl {
        id: "motion.dynamics_macro",
        min: 0.0,
        max: 1.0,
        neutral: 0.0,
    };

    /// One value that drives the depth and the rate of vibrato together;
    /// deeper and faster as it rises; the rate is never zero while the value
    /// is above zero.
    pub const VIBRATO_INTENSITY_CONTROL: ExpressionControl = ExpressionControl {
        id: "motion.vibrato_intensity",
        min: 0.0,
        max: 1.0,
        neutral: 0.0,
    };

    /// One value that drives the depth and the rate of a regular rise and fall
    /// in loudness together.
    pub const TREMOLO_INTENSITY_CONTROL: ExpressionControl = ExpressionControl {
        id: "motion.tremolo_intensity",
        min: 0.0,
        max: 1.0,
        neutral: 0.0,
    };
}
