//! Song and chart model for MeloPresto applications.
//!
//! This crate is the future home of `.melosong` parsing, validation, metadata,
//! tempo/key/mode maps, difficulty tracks, progression views, and normalized
//! note events.
//!
//! It should store musical events in MeloPresto structural terms, not browser MIDI
//! stand-ins or rendered label strings.

pub use melo_theory::Note;

mod document;
pub use document::*;

/// A note event in a normalized MeloPresto chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartNote {
    pub note: Note,
    pub onset_ms: u32,
    pub duration_ms: u32,
}

/// The harmonic-progression view of a `.melosong`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeloProgression {
    pub events: Vec<MeloProgressionEvent>,
}

/// A timed harmonic event aligned to the song's note-event clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeloProgressionEvent {
    pub onset_ms: u32,
    pub duration_ms: u32,
    pub root: Note,
    pub chord_tones: Vec<Note>,
    pub transition: Option<String>,
    pub analysis: Option<String>,
}
