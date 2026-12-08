// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use super::{builtin_pack, has_exact_canonical_keys, CanonicalNoteClassName, PackRights};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const PRONUNCIATION_SCHEMA: &str = "melo.pronunciation-profile.v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PronunciationEntry {
    pub phoneme_sequence: String,
    pub sung_form: String,
    pub source: String,
    pub melo_extrapolation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PronunciationProfile {
    pub schema: String,
    pub id: String,
    pub display_pack_id: String,
    pub display_name: String,
    pub language: String,
    pub tradition: String,
    pub phoneme_alphabet: String,
    pub status: String,
    pub entries: BTreeMap<String, PronunciationEntry>,
    pub provenance: Vec<String>,
    pub rights: PackRights,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PronunciationError {
    UnknownProfile(String),
    InvalidJson { id: String, reason: String },
    InvalidProfile { id: String, reason: String },
    OutOfScope(i32),
}

impl fmt::Display for PronunciationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownProfile(id) => write!(f, "unknown pronunciation profile: {id}"),
            Self::InvalidJson { id, reason } => {
                write!(f, "invalid pronunciation profile JSON {id}: {reason}")
            }
            Self::InvalidProfile { id, reason } => {
                write!(f, "invalid pronunciation profile {id}: {reason}")
            }
            Self::OutOfScope(n_gen) => write!(f, "nGen {n_gen} is outside the canonical range"),
        }
    }
}

impl std::error::Error for PronunciationError {}

struct BuiltinPronunciationProfile {
    id: &'static str,
    json: &'static str,
}

const BUILTIN_PRONUNCIATION_PROFILES: &[BuiltinPronunciationProfile] =
    &[BuiltinPronunciationProfile {
        id: "melo-canonical-solfa",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/pronunciations/melo-canonical-solfa.json"
        ),
    }];

pub fn builtin_pronunciation_profile_ids() -> Vec<&'static str> {
    BUILTIN_PRONUNCIATION_PROFILES
        .iter()
        .map(|profile| profile.id)
        .collect()
}

pub fn builtin_pronunciation_profile(id: &str) -> Result<PronunciationProfile, PronunciationError> {
    let builtin = BUILTIN_PRONUNCIATION_PROFILES
        .iter()
        .find(|profile| profile.id == id)
        .ok_or_else(|| PronunciationError::UnknownProfile(id.to_string()))?;
    let profile: PronunciationProfile =
        serde_json::from_str(builtin.json).map_err(|error| PronunciationError::InvalidJson {
            id: id.to_string(),
            reason: error.to_string(),
        })?;
    validate_pronunciation_profile(&profile)?;
    if profile.id != builtin.id {
        return invalid(
            &profile,
            "embedded id does not match the built-in profile id",
        );
    }
    Ok(profile)
}

pub fn pronunciation_for_n_gen(
    n_gen: i32,
    profile_id: &str,
) -> Result<PronunciationEntry, PronunciationError> {
    let name = CanonicalNoteClassName::from_nGen(n_gen)
        .map_err(|_| PronunciationError::OutOfScope(n_gen))?;
    let profile = builtin_pronunciation_profile(profile_id)?;
    profile
        .entries
        .get(name.as_str())
        .cloned()
        .ok_or_else(|| PronunciationError::InvalidProfile {
            id: profile.id,
            reason: format!("missing canonical entry {name}"),
        })
}

pub fn validate_pronunciation_profile(
    profile: &PronunciationProfile,
) -> Result<(), PronunciationError> {
    if profile.schema != PRONUNCIATION_SCHEMA {
        return invalid(profile, "schema must be melo.pronunciation-profile.v1");
    }
    if profile.id.trim().is_empty() || profile.id != profile.display_pack_id {
        return invalid(
            profile,
            "id must be nonempty and equal the stable display_pack_id",
        );
    }
    let display_pack =
        builtin_pack(&profile.display_pack_id).map_err(|_| PronunciationError::InvalidProfile {
            id: profile.id.clone(),
            reason: "display_pack_id must name a live display pack".to_string(),
        })?;
    if profile.display_name.trim().is_empty()
        || profile.language.trim().is_empty()
        || profile.tradition.trim().is_empty()
    {
        return invalid(profile, "identity and language fields must be nonempty");
    }
    if profile.phoneme_alphabet != "IPA" {
        return invalid(profile, "phoneme_alphabet must be IPA");
    }
    if profile.status != "validated" {
        return invalid(profile, "status must be validated before singing selection");
    }
    if profile.provenance.is_empty() || profile.provenance.iter().any(|item| item.trim().is_empty())
    {
        return invalid(profile, "provenance must be nonempty");
    }
    if profile.rights.copyright.trim().is_empty()
        || profile.rights.license.trim().is_empty()
        || profile
            .rights
            .source
            .as_deref()
            .is_none_or(|source| source.trim().is_empty())
    {
        return invalid(profile, "rights and source must be nonempty");
    }

    if !has_exact_canonical_keys(profile.entries.keys().map(String::as_str)) {
        return invalid(
            profile,
            "entries must contain exactly the 35 canonical keys",
        );
    }
    for (name, entry) in &profile.entries {
        if entry.phoneme_sequence.trim().is_empty()
            || entry.sung_form.trim().is_empty()
            || entry.source.trim().is_empty()
        {
            return invalid(
                profile,
                "every entry must contain phonemes, sung form, and source",
            );
        }
        if entry.phoneme_sequence
            == *display_pack
                .labels
                .get(name)
                .expect("validated display pack")
        {
            return invalid(profile, "display text is not a pronunciation");
        }
    }
    Ok(())
}

fn invalid<T>(profile: &PronunciationProfile, reason: &str) -> Result<T, PronunciationError> {
    Err(PronunciationError::InvalidProfile {
        id: profile.id.clone(),
        reason: reason.to_string(),
    })
}
