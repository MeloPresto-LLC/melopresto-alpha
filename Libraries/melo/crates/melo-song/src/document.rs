// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! Versioned exchange data. ARCH-001: validated Kernel notes remain the authority.
//! The snapshot parameter lets melo-api supply its existing exact temperament DTO
//! without a circular melo-song -> melo-api -> melo-song dependency.
use melo_theory::{CanonicalNoteClassName, Note, OctaveNumber};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SONG_FORMAT_VERSION: u32 = 4;
pub const MAX_SONG_BYTES: usize = 32 * 1024 * 1024;

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuralNote {
    pub n_per: i32,
    pub n_gen: i32,
}

impl StructuralNote {
    pub fn new(n_per: i32, n_gen: i32) -> Result<Self, String> {
        let note = Note::from_lattice(n_per, n_gen).map_err(|e| format!("{e:?}"))?;
        note.octave_number().map_err(|e| format!("{e:?}"))?;
        Ok(Self { n_per, n_gen })
    }

    pub fn from_named_octave(name: &str, octave: i32) -> Result<Self, String> {
        let class: CanonicalNoteClassName = name.parse().map_err(|e| format!("{e:?}"))?;
        let point = Note::from_class_and_octave(class.note_class(), OctaveNumber::new(octave))
            .map_err(|e| format!("{e:?}"))?
            .point();
        Self::new(point.nPer, point.nGen)
    }

    fn validate(self) -> Result<(), String> {
        Self::new(self.n_per, self.n_gen).map(|_| ())
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongNote {
    pub id: String,
    pub part_id: String,
    pub onset_us: i64,
    pub duration_us: i64,
    pub note: StructuralNote,
    pub strength: f32,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartRole {
    Melody,
    Harmony,
    Bass,
    Percussion,
    Other,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongPart {
    pub id: String,
    pub name: String,
    pub role: PartRole,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongSection {
    pub id: String,
    pub name: String,
    pub start_us: i64,
    pub end_us: i64,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Expert,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrangement {
    pub id: String,
    pub name: String,
    pub level: Difficulty,
    pub event_ids: Vec<String>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempoChange {
    pub at_us: i64,
    pub bpm: f64,
    pub numerator: u16,
    pub denominator: u16,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicalState<S, N = ()> {
    pub at_us: i64,
    pub revision: u64,
    pub tonic: StructuralNote,
    pub mode: String,
    pub require_gesture: bool,
    pub snapshot: S,
    pub notation: N,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRecord {
    pub name: String,
    pub sha256: String,
    pub license: String,
    pub transformation: String,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarmonicEvent {
    pub onset_us: i64,
    pub duration_us: i64,
    pub root: StructuralNote,
    pub chord_tones: Vec<StructuralNote>,
    pub analysis: Option<String>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackingAsset {
    pub relative_path: String,
    pub sha256: String,
    pub offset_us: i64,
    pub license: String,
    pub part_ids: Vec<String>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongDocument<S, N = ()> {
    pub format_version: u32,
    pub song_id: String,
    pub title: String,
    pub artist: String,
    pub license: String,
    pub duration_us: i64,
    pub parts: Vec<SongPart>,
    pub notes: Vec<SongNote>,
    pub sections: Vec<SongSection>,
    pub arrangements: Vec<Arrangement>,
    pub tempo_map: Vec<TempoChange>,
    pub state_map: Vec<MusicalState<S, N>>,
    pub provenance: Vec<SourceRecord>,
    #[serde(default)]
    pub harmony: Vec<HarmonicEvent>,
    #[serde(default)]
    pub backing: Vec<BackingAsset>,
}

fn ensure(ok: bool, error: impl Into<String>) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(error.into())
    }
}

fn ids<'a>(
    values: impl Iterator<Item = &'a str>,
    field: &str,
) -> Result<BTreeSet<&'a str>, String> {
    let mut seen = BTreeSet::new();
    for id in values {
        ensure(
            !id.trim().is_empty() && id.len() <= 256 && seen.insert(id),
            format!("{field}: empty, oversized or duplicate id {id:?}"),
        )?;
    }
    Ok(seen)
}

impl<S, N> SongDocument<S, N> {
    pub fn validate(&self) -> Result<(), String> {
        ensure(
            self.format_version == SONG_FORMAT_VERSION,
            "Unsupported song format; use explicit import",
        )?;
        ensure(
            !self.song_id.trim().is_empty()
                && !self.title.trim().is_empty()
                && !self.license.trim().is_empty(),
            "Song identity, title and license are required",
        )?;
        ensure(
            self.duration_us > 0 && self.duration_us <= 86_400_000_000,
            "Song duration must be positive and at most 24 hours",
        )?;
        let parts = ids(self.parts.iter().map(|p| p.id.as_str()), "parts")?;
        ensure(!parts.is_empty(), "At least one part is required")?;
        let notes = ids(self.notes.iter().map(|n| n.id.as_str()), "notes")?;
        let in_range = |start: i64, duration: i64| {
            start >= 0
                && duration > 0
                && start
                    .checked_add(duration)
                    .is_some_and(|end| end <= self.duration_us)
        };
        ensure(!notes.is_empty(), "Song has no notes")?;
        let mut previous = -1;
        for note in &self.notes {
            note.note.validate()?;
            ensure(
                parts.contains(note.part_id.as_str()),
                format!("Unknown part for {}", note.id),
            )?;
            ensure(
                in_range(note.onset_us, note.duration_us) && note.onset_us >= previous,
                format!("Unordered or out-of-range note {}", note.id),
            )?;
            ensure(
                note.strength.is_finite() && note.strength > 0.0 && note.strength <= 1.0,
                format!("Invalid note strength {}", note.id),
            )?;
            previous = note.onset_us;
        }
        ids(self.sections.iter().map(|s| s.id.as_str()), "sections")?;
        let mut end = 0;
        for section in &self.sections {
            ensure(
                section.start_us == end
                    && section.end_us > section.start_us
                    && section.end_us <= self.duration_us,
                "Sections must be ordered, contiguous, and inside the song",
            )?;
            end = section.end_us;
        }
        ensure(end == self.duration_us, "Sections must cover the song")?;
        ids(
            self.arrangements.iter().map(|a| a.id.as_str()),
            "arrangements",
        )?;
        ensure(
            !self.arrangements.is_empty(),
            "At least one arrangement is required",
        )?;
        for arrangement in &self.arrangements {
            let included = ids(
                arrangement.event_ids.iter().map(String::as_str),
                "arrangement event_ids",
            )?;
            ensure(
                !included.is_empty() && included.is_subset(&notes),
                "Arrangement has no notes or references unknown notes",
            )?;
        }
        ensure(
            self.tempo_map.first().is_some_and(|t| t.at_us == 0),
            "Tempo map must begin at zero",
        )?;
        previous = -1;
        for tempo in &self.tempo_map {
            ensure(
                tempo.at_us > previous
                    && tempo.at_us < self.duration_us
                    && tempo.bpm.is_finite()
                    && tempo.bpm > 0.0
                    && tempo.bpm <= 1000.0
                    && tempo.numerator > 0
                    && tempo.denominator.is_power_of_two(),
                "Invalid tempo/meter map",
            )?;
            previous = tempo.at_us;
        }
        ensure(
            self.state_map.first().is_some_and(|s| s.at_us == 0),
            "Musical state must begin at zero",
        )?;
        previous = -1;
        let mut revision = 0;
        for state in &self.state_map {
            state.tonic.validate()?;
            ensure(
                state.at_us > previous
                    && state.at_us < self.duration_us
                    && state.revision > revision,
                "Invalid state time/revision",
            )?;
            ensure(
                state.mode.parse::<CanonicalNoteClassName>().is_ok(),
                "Unknown MeloPresto mode",
            )?;
            previous = state.at_us;
            revision = state.revision;
        }
        for source in &self.provenance {
            ensure(
                valid_hash(&source.sha256) && !source.license.trim().is_empty(),
                "Invalid provenance",
            )?;
        }
        for event in &self.harmony {
            ensure(
                in_range(event.onset_us, event.duration_us),
                "Harmony event outside song",
            )?;
            event.root.validate()?;
            for note in &event.chord_tones {
                note.validate()?;
            }
        }
        for asset in &self.backing {
            let safe = std::path::Path::new(&asset.relative_path);
            ensure(
                !asset.relative_path.is_empty()
                    && !safe.is_absolute()
                    && safe
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                    && !asset.relative_path.contains('\\'),
                "Backing path must stay inside the song directory",
            )?;
            ensure(
                valid_hash(&asset.sha256)
                    && !asset.license.trim().is_empty()
                    && asset.part_ids.iter().all(|p| parts.contains(p.as_str())),
                "Invalid backing identity/parts",
            )?;
        }
        Ok(())
    }

    pub fn state_at(&self, at_us: i64) -> &MusicalState<S, N> {
        &self.state_map[self
            .state_map
            .partition_point(|s| s.at_us <= at_us)
            .saturating_sub(1)]
    }
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl<S: DeserializeOwned, N: DeserializeOwned> SongDocument<S, N> {
    pub fn parse(input: &str) -> Result<Self, String> {
        ensure(input.len() <= MAX_SONG_BYTES, "Song exceeds 32 MiB")?;
        let document: Self = serde_json::from_str(input).map_err(|e| e.to_string())?;
        document.validate()?;
        Ok(document)
    }
}
