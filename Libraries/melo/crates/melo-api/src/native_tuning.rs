// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Native instrument preparation from the same checked temperament library that
//! supplies its partial maps. No name-only temperament substitution is accepted.
use crate::error::{api_error, json_unreadable, ApiError, ApiErrorCode};
use crate::{
    DtDefinition, DtDefinitionDto, DtSnapshot, DtSnapshotDto, DtTuning, DtTuningDto, ModalEngine,
};

/// Pair a captured numeric state with its already agreed exact definition.
/// Revisions and effective event sequences belong to the performer, not to a
/// song's expected state labels.
pub fn captured_realtime_snapshot(prior:DtSnapshotDto,tuning:DtTuningDto,revision:u64,effective_sequence:u64)->Result<DtSnapshotDto, ApiError> {
    let mut next=crate::validate_realtime_snapshot(prior)?;
    if revision<=next.revision || effective_sequence<next.effective_sequence{
        return Err(api_error!(TuningSnapshotStale, "Captured state is stale";
            revision: revision, prior_revision: next.revision,
            effective_sequence: effective_sequence, prior_effective_sequence: next.effective_sequence));
    }
    next.revision=revision;next.effective_sequence=effective_sequence;next.tuning=tuning;
    crate::validate_realtime_snapshot(next)
}

pub fn create_realtime_snapshot(
    definition: DtDefinitionDto,
    tuning: DtTuningDto,
    revision: u64,
) -> Result<DtSnapshotDto, ApiError> {
    let snapshot = DtSnapshot::new(
        melo_realtime_export::NATIVE_SCHEMA_VERSION,
        revision,
        DtDefinition::try_from(definition)?,
        DtTuning::try_from(tuning)?,
        melo_realtime_export::FIRST_EFFECTIVE_SEQUENCE,
    )
    .map_err(crate::export_domain_error)?;
    Ok((&snapshot).into())
}

/// The syntonic temperament file the Kernel compiles in.
const SYNTONIC_TEMPERAMENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../Sounds/library/temperaments/syntonic.temperament.json"
));

/// The syntonic temperament's just-intonation pitches, which a staff's notes
/// are pulled toward. Version 1 supports only the syntonic temperament and a
/// staff names none. The Kernel computes them from the compiled-in file's
/// prime map, by the path a temperament takes into `melo-sound`.
pub(crate) fn syntonic_ji_map() -> Result<&'static dt_tuning::Dtf0JiMap, ApiError> {
    static MAP: std::sync::OnceLock<Result<dt_tuning::Dtf0JiMap, ApiError>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        melo_sound::read_temperament_str(SYNTONIC_TEMPERAMENT)
            .and_then(|temperament| temperament.ji_map())
            .map_err(ApiError::from)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The Kernel's syntonic definition, with the numeric mapping and comma read
/// from the checked temperament library.
pub(crate) fn syntonic_definition(prime_limit: u8) -> Result<DtDefinitionDto, ApiError> {
    let resource: serde_json::Value = serde_json::from_str(SYNTONIC_TEMPERAMENT)
    .map_err(|e| temperament_unreadable(&e))?;
    let temperament = melo_sound::read_temperament_str(SYNTONIC_TEMPERAMENT).map_err(ApiError::from)?;
    Ok(DtDefinitionDto {
        informative_name: "Syntonic".into(),
        prime_basis: [2, 3, 5, 7, 11],
        period_monzo: [1, 0, 0, 0, 0],
        generator_monzo: [-1, 1, 0, 0, 0],
        comma_monzos: vec![comma(&temperament)],
        subgroup_basis_monzos: vec![
            [1, 0, 0, 0, 0],
            [0, 1, 0, 0, 0],
            [0, 0, 1, 0, 0],
            [0, 0, 0, 1, 0],
            [0, 0, 0, 0, 1],
        ],
        canonical_mapping: mapping(&resource)?,
        prime_limit,
    })
}

/// A snapshot of the syntonic definition at the given numeric tuning.
pub fn syntonic_realtime_snapshot(
    tuning: DtTuningDto,
    revision: u64,
    prime_limit: u8,
) -> Result<DtSnapshotDto, ApiError> {
    create_realtime_snapshot(syntonic_definition(prime_limit)?, tuning, revision)
}
/// Temperament JSON that `serde_json` refused, with the parser's message.
pub(crate) fn temperament_unreadable(error: &serde_json::Error) -> ApiError {
    json_unreadable(ApiErrorCode::SoundTemperamentFileUnreadable, error, error.to_string())
}

pub(crate) fn mapping(resource: &serde_json::Value) -> Result<String, ApiError> {
    let rows: Vec<Vec<i32>> = serde_json::from_value(
        resource
            .get("prime_map_11limit")
            .ok_or_else(|| api_error!(SoundTemperamentMappingMissing, "Temperament has no exact mapping"))?
            .clone(),
    )
    .map_err(|e| temperament_unreadable(&e))?;
    if rows.len() != 2 || rows.iter().any(|row| row.len() != 5) {
        return Err(api_error!(SoundTemperamentMappingShape, "Temperament mapping must be two rows by five columns"));
    }
    Ok(format!(
        "[{}]",
        rows.iter()
            .map(|row| format!(
                "[{}]",
                row.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ))
            .collect::<Vec<_>>()
            .join(";")
    ))
}
/// A temperament's five-limit comma as the exponents of the primes 2, 3, 5,
/// 7 and 11.
pub(crate) fn comma(temperament: &melo_sound::Temperament) -> [i32; 5] {
    let [two, three, five] = temperament.comma_5limit;
    [two, three, five, 0, 0]
}

/// Configuration-rate operation: call on a stopped or new sound-production
/// component (`ModalEngine`). The Kernel sets the component to the first
/// temperament of its library that has the snapshot's exact definition
/// (`melo_sound::ModalEngine::temperament_with_exact_definition`) and returns
/// the component's actual numeric state after the float32 audio boundary.
pub fn prepare_modal_realtime_snapshot(
    engine: &mut ModalEngine,
    snapshot: DtSnapshotDto,
) -> Result<DtSnapshotDto, ApiError> {
    let snapshot = crate::validate_realtime_snapshot(snapshot)?;
    if engine.active_voice_count() != 0 {
        return Err(api_error!(
            SoundInstrumentVoicesActive,
            "Stop active voices before preparing the instrument";
            count: engine.active_voice_count()
        ));
    }
    let name = engine
        .inner
        .temperament_with_exact_definition(
            &snapshot.definition.canonical_mapping,
            &snapshot.definition.comma_monzos,
        )?
        .to_string();
    let tuning = snapshot.tuning;
    let prime_limit = snapshot.definition.prime_limit;
    let prime_index = melo_sound::prime_limit_code(prime_limit)
        .ok_or_else(|| api_error!(RealtimePrimeLimitOutOfDomain, "Unsupported prime limit"; value: prime_limit))?
        as f32;
    engine.set_tuning_snapshot(
        &name,
        tuning.generator_cents as f32,
        tuning.period_cents as f32,
        tuning.reference_tone_hz as f32,
        prime_index,
        tuning.tone_diamond_x,
        tuning.tone_diamond_y,
    )?;
    let actual = engine.realtime_tuning_snapshot()?;
    let mut prepared = snapshot;
    prepared.tuning = actual;
    crate::validate_realtime_snapshot(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_snapshot_uses_checked_mapping_not_conformance_fixture() {
        let snapshot = syntonic_realtime_snapshot(
            DtTuningDto {
                generator_cents: 700.0,
                period_cents: 1200.0,
                reference_tone_hz: 293.6647679174076,
                tone_diamond_x: 0.0,
                tone_diamond_y: 0.0,
            },
            1,
            11,
        )
        .unwrap();
        assert_eq!(
            snapshot.definition.canonical_mapping,
            "[[1,1,0,-3,11];[0,1,4,10,-13]]"
        );
        assert_eq!(
            crate::validate_realtime_snapshot(snapshot.clone()).unwrap(),
            snapshot
        );
    }
}
