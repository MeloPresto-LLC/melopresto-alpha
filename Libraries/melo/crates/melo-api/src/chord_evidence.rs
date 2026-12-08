// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Typed evidence transport and live score consistency. Full name realization is
//! verified by the naming producer; modal bass resolution remains Kernel-owned.
use crate::error::{api_error, json_unreadable, ApiError, ApiErrorCode};
use melo_note_class::{MAX_NGEN, MIN_NGEN};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct Interval {
    offset: String,
    duration: String,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct Point {
    n_per: Option<i32>,
    n_gen: i32,
    height: f64,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct Observation {
    status: String,
    notes: Vec<Point>,
    bass_ngen: Option<i32>,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct PerformedEvidence {
    schema: String,
    analysis: Value,
    interval: Interval,
    observation: Observation,
    naming: Value,
    function_basis: String,
    disagreements: Value,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct TimedObservation {
    interval: Interval,
    observation: Observation,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct HarmonicEvidence {
    schema: String,
    analysis: Value,
    interval: Interval,
    naming: Value,
    observation_status: String,
    observations: Vec<TimedObservation>,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
enum Evidence {
    Harmonic(HarmonicEvidence),
    Performed(PerformedEvidence),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LiveNote {
    offset: String,
    duration: String,
    n_per: i32,
    n_gen: i32,
    /// Frequency from the Kernel note projection, never host MIDI arithmetic.
    height: f64,
}
// Bounded inputs keep products and interval sums safely inside i128.
#[derive(Clone, Copy, Debug, Eq)]
struct Time(i128, i128);
impl Time {
    fn parse(s: &str) -> Result<Self, ApiError> {
        let (n, d) = s.split_once('/').unwrap_or((s, "1"));
        let n = n
            .parse::<i64>()
            .map_err(|_| api_error!(ChordTimeNumeratorUnreadable, "invalid rational numerator"; text: s))?;
        let d = d
            .parse::<i64>()
            .map_err(|_| api_error!(ChordTimeDenominatorUnreadable, "invalid rational denominator"; text: s))?;
        const LIMIT: i64 = 1_000_000_000;
        const RANGE: &str = "rational outside supported score range";
        if d <= 0 || d > LIMIT {
            return Err(api_error!(ChordTimeDenominatorOutOfRange, RANGE; value: d, min: 1, max: LIMIT));
        }
        if n.unsigned_abs() > LIMIT as u64 {
            return Err(api_error!(ChordTimeNumeratorOutOfRange, RANGE; value: n, min: -LIMIT, max: LIMIT));
        }
        Ok(Self(i128::from(n), i128::from(d)))
    }
    fn plus(self, other: Self) -> Self {
        Self(self.0 * other.1 + other.0 * self.1, self.1 * other.1)
    }
}
impl PartialEq for Time {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl PartialOrd for Time {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Time {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.0 * other.1).cmp(&(other.0 * self.1))
    }
}
fn bounds(offset: &str, duration_text: &str) -> Result<(Time, Time), ApiError> {
    let start = Time::parse(offset)?;
    let duration = Time::parse(duration_text)?;
    if duration.0 <= 0 {
        return Err(api_error!(ChordEvidenceDurationNotPositive, "chord evidence requires positive duration";
            text: duration_text));
    }
    Ok((start, start.plus(duration)))
}
fn integer(v: &Value) -> Result<i32, ApiError> {
    v.as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| api_error!(ChordEvidenceIntegerMissing, "missing integer note coordinate"))
}
fn members(v: &Value) -> Result<BTreeSet<i32>, ApiError> {
    v.as_array()
        .ok_or_else(|| api_error!(ChordEvidenceMembershipMissing, "missing chord membership"))?
        .iter()
        .map(integer)
        .collect()
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    v[key].as_str().ok_or_else(|| api_error!(ChordEvidenceTextMissing, format!("missing {key}"); key: key))
}
fn evidence_unreadable(err: serde_json::Error) -> ApiError {
    json_unreadable(ApiErrorCode::ChordEvidenceUnreadable, &err, format!("invalid chord evidence: {err}"))
}
fn analysis_identity(analysis: &Value) -> Result<(), ApiError> {
    const IDENTITY: &str = "missing analytical source identity";
    if analysis["id"].as_str().is_none_or(str::is_empty) {
        return Err(api_error!(ChordEvidenceAnalysisIdMissing, IDENTITY));
    }
    if !analysis["source"].is_object() {
        return Err(api_error!(ChordEvidenceAnalysisSourceMissing, IDENTITY));
    }
    Ok(())
}
fn offset_differs(offset: &str) -> ApiError {
    api_error!(ChordEvidenceOffsetDiffers, "the given position is not the start of the evidence interval"; offset: offset)
}
fn observed_points(points: &[Point]) -> Result<(), ApiError> {
    for point in points {
        if !point.height.is_finite() {
            return Err(api_error!(ChordObservationHeightNotFinite, "nonfinite observed height"));
        }
        melo_note_class::NoteClass::from_nGen(point.n_gen).map_err(|_| {
            api_error!(ChordObservationNoteClassOutOfScope, "note class out of range";
                value: point.n_gen, min: MIN_NGEN, max: MAX_NGEN)
        })?;
    }
    Ok(())
}
fn display_name(naming: &Value, name: &str, message: &str) -> Result<(), ApiError> {
    if text(naming, "name")? != name {
        return Err(api_error!(ChordNamingNameDiffers, message; name: name));
    }
    if text(&naming["result"], "name")? != name {
        return Err(api_error!(ChordNamingResultNameDiffers, message; name: name));
    }
    let (parsed, notes) = crate::chord_name::canonical_name_and_notes(name)?;
    let note_list = matches!(parsed, melo_chord::ChordName::DocumentedUnknown(_));
    let kind = if note_list { "DocumentedUnknown" } else { "Named" };
    if naming["result"]["kind"] != kind {
        return Err(api_error!(ChordNamingResultNotNamed, message));
    }
    if note_list {
        let named: BTreeSet<_> = notes.sounding.iter().map(|note| note.nGen()).collect();
        if named != members(&naming["native_input"]["notes_ngen"])? {
            return Err(api_error!(ChordNamingMembershipDiffers, "note-list membership differs from naming input"));
        }
        let bass = integer(&naming["native_input"]["bass_ngen"])?;
        if notes.bass.nGen() != bass {
            return Err(api_error!(ChordNamingBassNotLowest, "note-list bass differs from naming input";
                bass_ngen: notes.bass.nGen(), lowest_ngen: bass));
        }
    }
    Ok(())
}
/// The bass a chord name states after its slash, read by the Kernel's one
/// chord-name reader in the pack `melo-canonical-solfa`, which the evidence
/// is written in: the whole name is read and its notes resolved, and a name
/// without a slash states no bass.
fn explicit_bass(name: &str) -> Result<Option<melo_note_class::NoteClass>, ApiError> {
    let (parsed, notes) = crate::chord_name::canonical_name_and_notes(name)?;
    let stated = matches!(&parsed, melo_chord::ChordName::Functional(functional) if functional.bass.is_some());
    Ok(stated.then_some(notes.bass))
}
pub fn chord_evidence_validate(
    value: &Value,
    name: &str,
    live: Option<&Value>,
    offset: Option<&str>,
) -> Result<Value, ApiError> {
    match serde_json::from_value::<Evidence>(value.clone())
        .map_err(evidence_unreadable)?
    {
        Evidence::Harmonic(e) => validate_harmonic(&e, name, live, offset),
        Evidence::Performed(_) => validate_performed(value, name, live, offset),
    }
}
fn validate_performed(
    value: &Value,
    name: &str,
    live: Option<&Value>,
    offset: Option<&str>,
) -> Result<Value, ApiError> {
    let e: PerformedEvidence = serde_json::from_value(value.clone())
        .map_err(evidence_unreadable)?;
    if e.schema != "melo.chord-evidence.v1" {
        return Err(api_error!(ChordEvidenceSchemaUnknown, "unknown chord evidence schema"; schema: e.schema));
    }
    analysis_identity(&e.analysis)?;
    let (start, end) = bounds(&e.interval.offset, &e.interval.duration)?;
    let (analysis_start, analysis_end) =
        bounds(text(&e.analysis, "offset")?, text(&e.analysis, "duration")?)?;
    if start < analysis_start || end > analysis_end {
        return Err(api_error!(ChordPerformedIntervalOutsideAnalysis, "performed interval exceeds analysis"));
    }
    if let Some(offset) = offset {
        if Time::parse(offset)? != start {
            return Err(offset_differs(offset));
        }
    }
    let mut declared = members(&e.analysis["declared_members"])?;
    declared.extend(members(&e.analysis["declared_additions"])?);
    if declared != members(&e.analysis["native_input"]["notes_ngen"])? {
        return Err(api_error!(ChordAnalysisDeclaredToneLost, "analytical membership lost a declared tone"));
    }
    const UNOBSERVED: &str = "displayed performed chord requires observed notes";
    if e.observation.status != "score_observed" {
        return Err(api_error!(ChordObservationStatusNotObserved, UNOBSERVED; status: e.observation.status));
    }
    if e.observation.notes.is_empty() {
        return Err(api_error!(ChordObservationNotesEmpty, UNOBSERVED));
    }
    observed_points(&e.observation.notes)?;
    let observed: BTreeSet<_> = e.observation.notes.iter().map(|p| p.n_gen).collect();
    let input = &e.naming["native_input"];
    if observed != members(&input["notes_ngen"])? {
        return Err(api_error!(ChordNamingMembershipDiffers, "naming membership differs from observed notes"));
    }
    let lowest = e
        .observation
        .notes
        .iter()
        .min_by(|a, b| a.height.total_cmp(&b.height).then(a.n_gen.cmp(&b.n_gen)))
        .unwrap();
    const BASS: &str = "naming bass differs from lowest observed note";
    if e.observation.bass_ngen != Some(lowest.n_gen) {
        return Err(api_error!(ChordObservationBassNotLowest, BASS;
            bass_ngen: e.observation.bass_ngen, lowest_ngen: lowest.n_gen));
    }
    let naming_bass = integer(&input["bass_ngen"])?;
    if naming_bass != lowest.n_gen {
        return Err(api_error!(ChordNamingBassNotLowest, BASS; bass_ngen: naming_bass, lowest_ngen: lowest.n_gen));
    }
    if !input["analytical_root_ngen"].is_null() {
        let root = integer(&input["analytical_root_ngen"])?;
        if input["analytical_root_sounded"].as_bool() != Some(observed.contains(&root)) {
            return Err(api_error!(ChordNamingSoundedRootContradicted,
                "sounded-root assertion contradicts observed notes"; root_ngen: root));
        }
    }
    display_name(&e.naming, name, "display name differs from generated derivation")?;
    if let Some(bass) = explicit_bass(name)? {
        if bass.nGen() != lowest.n_gen {
            return Err(api_error!(ChordSlashBassDiffersFromObserved, "slash selector differs from observed bass";
                bass_ngen: bass.nGen(), observed_ngen: lowest.n_gen));
        }
    }
    validate_live(&e.observation, start, end, live)?;
    Ok(json!({"offset": e.interval.offset, "duration": e.interval.duration, "name": name}))
}
fn validate_live(
    observation: &Observation,
    start: Time,
    end: Time,
    live: Option<&Value>,
) -> Result<(), ApiError> {
    if let Some(live) = live {
        let live: Vec<LiveNote> = serde_json::from_value(live.clone())
            .map_err(|err| json_unreadable(ApiErrorCode::ChordLiveNotesUnreadable, &err, format!("invalid live notes: {err}")))?;
        let mut spans = Vec::new();
        let mut boundaries = BTreeSet::from([start, end]);
        for note in live {
            let (left, right) = bounds(&note.offset, &note.duration)?;
            const FREQUENCY: &str = "invalid live sounding frequency";
            if !note.height.is_finite() {
                return Err(api_error!(ChordLiveNoteHeightNotFinite, FREQUENCY));
            }
            if note.height <= 0.0 {
                return Err(api_error!(ChordLiveNoteHeightNotPositive, FREQUENCY; value: note.height));
            }
            if left < end && right > start {
                boundaries.insert(left.max(start));
                boundaries.insert(right.min(end));
                spans.push((left, right, note));
            }
        }
        let expected: BTreeSet<_> = observation
            .notes
            .iter()
            .map(|p| {
                p.n_per
                    .map(|period| (period, p.n_gen))
                    .ok_or_else(|| api_error!(ChordObservationRegisterMissing,
                        "score binding requires register coordinates"; n_gen: p.n_gen))
            })
            .collect::<Result<_, _>>()?;
        for at in boundaries.into_iter().filter(|at| *at < end) {
            let active: Vec<_> = spans
                .iter()
                .filter(|(left, right, _)| *left <= at && *right > at)
                .map(|(_, _, note)| note)
                .collect();
            let actual: BTreeSet<_> = active.iter().map(|n| (n.n_per, n.n_gen)).collect();
            let bass = active
                .iter()
                .min_by(|a, b| a.height.total_cmp(&b.height).then(a.n_gen.cmp(&b.n_gen)))
                .map(|n| n.n_gen);
            if actual != expected {
                return Err(api_error!(ChordEvidenceNotesDiffer,
                    "the given sounding notes differ from the notes the evidence observed"));
            }
            if bass != observation.bass_ngen {
                return Err(api_error!(ChordEvidenceBassDiffers,
                    "the given bass differs from the bass the evidence observed"));
            }
        }
    }
    Ok(())
}
fn validate_harmonic(
    e: &HarmonicEvidence,
    name: &str,
    live: Option<&Value>,
    offset: Option<&str>,
) -> Result<Value, ApiError> {
    if e.schema != "melo.chord-evidence.v1" {
        return Err(api_error!(ChordEvidenceSchemaUnknown, "unknown chord evidence schema"; schema: e.schema));
    }
    analysis_identity(&e.analysis)?;
    let (start, end) = bounds(&e.interval.offset, &e.interval.duration)?;
    let analysis_bounds = bounds(text(&e.analysis, "offset")?, text(&e.analysis, "duration")?)?;
    if (start, end) != analysis_bounds {
        return Err(api_error!(ChordHarmonicSpanDiffersFromAnalysis,
            "harmonic display must cover its established analytical span"));
    }
    if let Some(at) = offset.filter(|at| Time::parse(at).ok() != Some(start)) {
        return Err(offset_differs(at));
    }
    let mut declared = members(&e.analysis["declared_members"])?;
    declared.extend(members(&e.analysis["declared_additions"])?);
    if declared != members(&e.analysis["native_input"]["notes_ngen"])? {
        return Err(api_error!(ChordAnalysisDeclaredToneLost, "analytical membership lost a declared tone"));
    }
    for key in [
        "native_input",
        "name",
        "identity",
        "result",
        "construction_choice",
    ] {
        if e.naming[key] != e.analysis[key] {
            return Err(api_error!(ChordHarmonicNamingDiffersFromAnalysis,
                "harmonic naming differs from analytical derivation"; key: key));
        }
    }
    display_name(&e.naming, name, "display name differs from harmonic derivation")?;
    if let Some(bass) = explicit_bass(name)? {
        let analysis_bass = integer(&e.naming["native_input"]["bass_ngen"])?;
        if bass.nGen() != analysis_bass {
            return Err(api_error!(ChordSlashBassDiffersFromAnalysis, "slash selector differs from analytical bass";
                bass_ngen: bass.nGen(), analysis_ngen: analysis_bass));
        }
    }
    if e.observation_status == "unavailable" {
        const UNAVAILABLE: &str = "unavailable observations cannot bind a live score";
        if !e.observations.is_empty() {
            return Err(api_error!(ChordUnavailableObservationsNotEmpty, UNAVAILABLE; count: e.observations.len()));
        }
        if live.is_some() {
            return Err(api_error!(ChordUnavailableObservationsLiveGiven, UNAVAILABLE));
        }
    } else {
        if e.observation_status != "score_observed" {
            return Err(api_error!(ChordObservationStatusUnknown, "unknown harmonic observation status";
                status: e.observation_status));
        }
        let mut at = start;
        for item in &e.observations {
            let (left, right) = bounds(&item.interval.offset, &item.interval.duration)?;
            const SEAM: &str = "harmonic observations leave a gap or overlap";
            if left > at {
                return Err(api_error!(ChordHarmonicObservationsGap, SEAM));
            }
            if left < at {
                return Err(api_error!(ChordHarmonicObservationsOverlap, SEAM));
            }
            if right > end {
                return Err(api_error!(ChordHarmonicObservationsBeyondSpan, SEAM));
            }
            let observed = &item.observation;
            let status = if observed.notes.is_empty() {
                "silent"
            } else {
                "score_observed"
            };
            if observed.status != status {
                return Err(api_error!(ChordObservationStatusDiffers, "observation status differs from notes";
                    status: observed.status, expected: status));
            }
            observed_points(&observed.notes)?;
            let bass = observed
                .notes
                .iter()
                .min_by(|a, b| a.height.total_cmp(&b.height).then(a.n_gen.cmp(&b.n_gen)))
                .map(|p| p.n_gen);
            if bass != observed.bass_ngen {
                return Err(api_error!(ChordObservationBassNotLowest, "observation bass differs from lowest note";
                    bass_ngen: observed.bass_ngen, lowest_ngen: bass));
            }
            validate_live(observed, left, right, live)?;
            at = right;
        }
        if at != end {
            return Err(api_error!(ChordHarmonicObservationsShortOfSpan, "harmonic observations do not cover the span"));
        }
    }
    Ok(json!({"offset": e.interval.offset, "duration": e.interval.duration, "name": name}))
}

/// `Specs/schemas/chord-evidence-v1.schema.json` is the JSON Schema of the
/// chord-evidence reader types (`GEN-003`). `tools/generate_chord_evidence_schema.py`
/// runs this test; with `MELO_WRITE_CHORD_EVIDENCE_SCHEMA` set it rewrites the
/// file (`KERN-015`: the schema printer is test code, not a `melo-api` function).
#[cfg(all(test, feature = "song-schema"))]
mod schema {
    #[test]
    fn chord_evidence_schema_file_matches_the_reader_types() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Specs/schemas/chord-evidence-v1.schema.json"
        );
        let schema = serde_json::to_string_pretty(&schemars::schema_for!(super::Evidence))
            .expect("chord-evidence schema JSON");
        let content = format!("{schema}\n");
        if std::env::var_os("MELO_WRITE_CHORD_EVIDENCE_SCHEMA").is_some() {
            std::fs::write(path, &content).expect("write the chord-evidence schema");
        } else {
            let checked = std::fs::read_to_string(path).expect("read the chord-evidence schema");
            assert!(
                checked == content,
                "Chord evidence schema differs; run tools/generate_chord_evidence_schema.py"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn evidence() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/chord-evidence.json")).unwrap()
    }
    fn live(e: &Value) -> Value {
        Value::Array(e["observation"]["notes"].as_array().unwrap().iter().map(|p| json!({
            "offset":"18", "duration":"1/2", "n_per":p["n_per"], "n_gen":p["n_gen"], "height":p["height"]
        })).collect())
    }
    #[test]
    fn generated_evidence_and_exact_live_span_are_valid() {
        let e = evidence();
        assert!(chord_evidence_validate(
            &e,
            text(&e["naming"], "name").unwrap(),
            Some(&live(&e)),
            Some("36/2")
        )
        .is_ok());
    }
    #[test]
    fn release_inside_interval_and_undo_revalidate() {
        let e = evidence();
        let mut notes = live(&e);
        let name = text(&e["naming"], "name").unwrap();
        notes[0]["duration"] = json!("1/4");
        let refused = chord_evidence_validate(&e, name, Some(&notes), None).unwrap_err();
        assert_eq!(refused.code_text(), "chord.evidence.notes_differ");
        assert_eq!(refused.message(), "the given sounding notes differ from the notes the evidence observed");
        notes[0]["duration"] = json!("1/2");
        assert!(chord_evidence_validate(&e, name, Some(&notes), None).is_ok());
        let moved = chord_evidence_validate(&e, name, Some(&notes), Some("19")).unwrap_err();
        assert_eq!(moved.code_text(), "chord.evidence.offset_differs");
        assert_eq!(moved.field("offset"), Some(&json!("19")));
        assert_eq!(moved.message(), "the given position is not the start of the evidence interval");
    }
    #[test]
    fn register_change_and_bass_reordering_differ_from_the_evidence() {
        let e = evidence();
        let name = text(&e["naming"], "name").unwrap();
        let mut notes = live(&e);
        notes[0]["n_per"] = json!(99);
        assert_eq!(
            chord_evidence_validate(&e, name, Some(&notes), None).unwrap_err().code_text(),
            "chord.evidence.notes_differ"
        );
        let mut notes = live(&e);
        notes[1]["height"] = json!(1.0);
        let refused = chord_evidence_validate(&e, name, Some(&notes), None).unwrap_err();
        assert_eq!(refused.code_text(), "chord.evidence.bass_differs");
        assert_eq!(refused.message(), "the given bass differs from the bass the evidence observed");
    }
    #[test]
    fn corrupted_or_unbound_evidence_is_refused() {
        let e = evidence();
        let name = text(&e["naming"], "name").unwrap();
        for path in ["duration", "offset"] {
            let mut broken = e.clone();
            broken["interval"][path] = json!("1/0");
            assert!(chord_evidence_validate(&broken, name, None, None).is_err());
        }
        let mut broken = e.clone();
        broken["naming"]["native_input"]["notes_ngen"] = json!([0]);
        assert!(chord_evidence_validate(&broken, name, None, None).is_err());
        let mut broken = e.clone();
        broken["naming"]["native_input"]["analytical_root_sounded"] = json!(true);
        assert!(chord_evidence_validate(&broken, name, None, None).is_err());
        assert!(chord_evidence_validate(&e, "Re5", None, None).is_err());
    }
    #[test]
    fn harmonic_span_names_delayed_root_once_and_checks_full_live_timeline() {
        let e: Value =
            serde_json::from_str(include_str!("../tests/fixtures/harmonic-evidence.json")).unwrap();
        let mut notes = Vec::new();
        for item in e["observations"].as_array().unwrap() {
            for p in item["observation"]["notes"].as_array().unwrap() {
                notes.push(json!({"offset":item["interval"]["offset"], "duration":item["interval"]["duration"],
                    "n_per":p["n_per"], "n_gen":p["n_gen"], "height":p["height"]}));
            }
        }
        let live = json!(notes);
        assert!(chord_evidence_validate(&e, "Ri:m3³", Some(&live), Some("18")).is_ok());
        assert!(chord_evidence_validate(&e, "Re5", Some(&live), Some("18")).is_err());
        let mut broken = e.clone();
        broken["observations"].as_array_mut().unwrap().pop();
        assert_eq!(
            chord_evidence_validate(&broken, "Ri:m3³", None, None).unwrap_err().code_text(),
            "chord.harmonic_observations.short_of_span"
        );
        let mut changed = live.clone();
        changed[0]["duration"] = json!("1/4");
        assert_eq!(
            chord_evidence_validate(&e, "Ri:m3³", Some(&changed), None).unwrap_err().code_text(),
            "chord.evidence.notes_differ"
        );
        assert_eq!(
            chord_evidence_validate(&e, "Ri:m3³", Some(&live), Some("19")).unwrap_err().code_text(),
            "chord.evidence.offset_differs"
        );
        assert!(chord_evidence_validate(&e, "Ri:m3³", Some(&live), None).is_ok());
    }
}
