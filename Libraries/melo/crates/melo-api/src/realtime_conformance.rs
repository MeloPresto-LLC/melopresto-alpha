// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::error::{api_error, ApiError};
use melo_realtime_export::{DtDefinition, DtSnapshot, DtTuning};

pub fn realtime_export_conformance_snapshot(
    revision: u64,
    alternate_mapping: bool,
) -> Result<DtSnapshot, ApiError> {
    // The corpus carries the Kernel's own syntonic definition, read from the
    // checked temperament library. The alternate keeps the name and changes
    // one mapping entry, so a receiver can prove that it compares definitions
    // exactly and not by name.
    let mut definition = crate::native_tuning::syntonic_definition(11)?;
    if alternate_mapping {
        definition.canonical_mapping = with_last_entry_raised(&definition.canonical_mapping)?;
    }
    let definition = DtDefinition::try_from(definition)?;
    let tuning = DtTuning::new(1200.0, 700.0, 293.66, 50.0, 0.0).map_err(ApiError::from)?;
    DtSnapshot::new(1, revision, definition, tuning, revision * 10).map_err(ApiError::from)
}

/// The mapping text with its final integer raised by one.
fn with_last_entry_raised(mapping: &str) -> Result<String, ApiError> {
    let body = mapping
        .strip_suffix("]]")
        .ok_or_else(|| {
            api_error!(RealtimeConformanceMappingUnterminated, "Mapping text does not end a matrix"; text: mapping)
        })?;
    let (head, last) = body
        .rsplit_once(',')
        .ok_or_else(|| {
            api_error!(RealtimeConformanceMappingNoFinalEntry, "Mapping text has no final entry"; text: mapping)
        })?;
    let last: i32 = last.parse().map_err(|_| {
        api_error!(RealtimeConformanceMappingEntryNotInteger, "Mapping entry is not an integer"; text: last)
    })?;
    Ok(format!("{head},{}]]", last + 1))
}
