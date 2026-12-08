// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! C ABI (Application Binary Interface) binding crate over `melo-api` for
//! the MuseScore fork — MeloStaff Milestone 1 Decisions 1a and 2a
//! (owner-resolved 2026-08-13). This crate is the GPL/Apache license seam:
//! the fork links the staticlib and sees exactly three public C roles —
//! an ABI-version query, one versioned aggregate JSON request/response
//! call, and one Rust-owned result-string free function. Kernel types
//! never cross the boundary; every musical fact travels as JSON derived by
//! the Kernel (`API-002`: wrap, never duplicate).
//!
//! Safety contract: a Rust panic never unwinds across the ABI
//! (`catch_unwind` on every entry); null pointers, malformed UTF-8,
//! malformed JSON, unsupported contract versions, and invalid note data
//! all return deterministic error envelopes; every returned string is
//! allocated here and must be released through
//! [`melo_musescore_bridge_free`] exactly once.

pub mod projector_abi;
mod native_score_input;

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// The bridge ABI version. Bumped only on breaking changes to the three
/// C roles or the request/response envelope.
pub const ABI_VERSION: u32 = 2;

/// The note-label pack MeloPresto Score writes chord names in.
const CHORD_NAME_PACK: &str = "melo-canonical-solfa";

/// C role 1: the ABI-version query.
#[no_mangle]
pub extern "C" fn melo_musescore_bridge_abi_version() -> u32 {
    ABI_VERSION
}

/// C role 2: the single versioned aggregate request/response call. The
/// request is a UTF-8 JSON envelope `{"abi": 2, "op": "...", ...}`; the
/// response is always a newly allocated JSON envelope `{"ok": true,
/// "result": ...}` or `{"ok": false, "error": "..."}` — including for
/// null/invalid input — and never a null pointer.
#[no_mangle]
pub extern "C" fn melo_musescore_bridge_request(request: *const c_char) -> *mut c_char {
    let outcome = catch_unwind(AssertUnwindSafe(|| dispatch_raw(request)));
    let envelope = match outcome {
        Ok(envelope) => envelope,
        Err(_) => error_envelope("panic contained at the bridge boundary"),
    };
    // A JSON envelope never contains interior NULs; the fallback covers
    // the theoretical failure without panicking.
    CString::new(envelope)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":"interior NUL"}"#).unwrap())
        .into_raw()
}

/// C role 3: release a string returned by
/// [`melo_musescore_bridge_request`]. Null is a safe no-op; anything else
/// must be a pointer previously returned by this crate, passed exactly
/// once.
///
/// # Safety
/// The pointer contract above is the caller's obligation; double-free or
/// foreign pointers are undefined behavior, as with any C `free`.
#[no_mangle]
pub unsafe extern "C" fn melo_musescore_bridge_free(result: *mut c_char) {
    if !result.is_null() {
        drop(unsafe { CString::from_raw(result) });
    }
}

/// A cents value crossing the JSON boundary must be a real number.
fn finite_cents(cents: f64) -> Result<serde_json::Value, BridgeError> {
    serde_json::Number::from_f64(cents)
        .map(serde_json::Value::Number)
        .ok_or_else(|| BridgeError::from("non-finite cents"))
}
fn error_envelope(detail: &str) -> String {
    serde_json::json!({"ok": false, "error": detail}).to_string()
}

/// Why a request failed. A refusal from `melo-api` keeps its code and fields
/// beside its message; a sentence this bridge writes itself (the Score
/// personality's, `KERN-012`) has no code.
#[derive(Debug)]
struct BridgeError {
    message: String,
    coded: Option<melo_api::ApiError>,
}

impl From<String> for BridgeError {
    fn from(message: String) -> Self {
        Self { message, coded: None }
    }
}

impl From<&str> for BridgeError {
    fn from(message: &str) -> Self {
        Self::from(message.to_string())
    }
}

impl From<melo_api::ApiError> for BridgeError {
    fn from(error: melo_api::ApiError) -> Self {
        Self { message: error.message().to_string(), coded: Some(error) }
    }
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// `{"code":"…","error":"…","fields":{…},"ok":false}` for a `melo-api`
/// refusal, whose `error` is its message; `{"error":"…","ok":false}` for a
/// sentence of this bridge. MeloPresto Score reads only `error`.
fn failure_envelope(error: &BridgeError) -> String {
    match &error.coded {
        Some(coded) => format!(
            "{{\"code\":{},\"error\":{},\"fields\":{},\"ok\":false}}",
            serde_json::Value::from(coded.code_text()),
            serde_json::Value::from(coded.message()),
            coded.fields_json()
        ),
        None => error_envelope(&error.message),
    }
}

/// MeloPresto Score's sentence for a generated chord name whose evidence
/// differs from the score (`KERN-012`: the editing words are the Score's).
/// `melo-api` says what differs; the refusal keeps its code and fields and
/// carries this sentence as its message. Every other refusal passes as it is.
fn chord_evidence_refusal(error: melo_api::ApiError) -> BridgeError {
    use melo_api::{ApiError, ApiErrorCode};
    const MOVED: &str = "Generated chord name is stale: moved from its evidence interval.";
    const CHANGED: &str = "Generated chord name is stale: its sounding notes or bass changed. Review or regenerate the name.";
    // One `ApiError::new` per code, so that `tools/error_codes_table.py`
    // finds each sentence at its code.
    let fields = error.fields().to_vec();
    if error.code() == ApiErrorCode::ChordEvidenceOffsetDiffers {
        return ApiError::new(ApiErrorCode::ChordEvidenceOffsetDiffers, fields, MOVED).into();
    }
    if error.code() == ApiErrorCode::ChordEvidenceNotesDiffer {
        return ApiError::new(ApiErrorCode::ChordEvidenceNotesDiffer, fields, CHANGED).into();
    }
    if error.code() == ApiErrorCode::ChordEvidenceBassDiffers {
        return ApiError::new(ApiErrorCode::ChordEvidenceBassDiffers, fields, CHANGED).into();
    }
    error.into()
}

fn ok_envelope(result: serde_json::Value) -> String {
    serde_json::json!({"ok": true, "result": result}).to_string()
}

fn dispatch_raw(request: *const c_char) -> String {
    if request.is_null() {
        return error_envelope("null request pointer");
    }
    let text = match unsafe { CStr::from_ptr(request) }.to_str() {
        Ok(text) => text,
        Err(_) => return error_envelope("request is not valid UTF-8"),
    };
    match dispatch(text) {
        Ok(result) => ok_envelope(result),
        Err(error) => failure_envelope(&error),
    }
}

/// The three MeloPresto Synth plug-in parameters the Score drives when it
/// hosts that plug-in. The plug-in's registry owns the identifiers
/// (`melo-synth-bridge`, `KERN-013`); a test holds these to it.
const SYNTH_PARAM_GENERATOR_CENTS: u32 = 0x4A53_0020;
const SYNTH_PARAM_TONE_DIAMOND_X: u32 = 0x4A53_0022;
const SYNTH_PARAM_TONE_DIAMOND_Y: u32 = 0x4A53_0023;

/// The words the Score shows for each named Tone Diamond point. The Kernel
/// names the points by code and owns their coordinates; the wording is the
/// Score's (`KERN-003`, `KERN-012`).
const TONE_DIAMOND_SETTING_LABELS: [(&str, &str); 2] = [
    ("max-consonance", "Max Consonance"),
    ("major-ji", "Major JI"),
];

/// The Score's Tone Diamond menu: the Kernel's named points with the Score's
/// labels, and the plug-in parameters each choice is sent to.
fn tone_diamond_settings() -> Result<serde_json::Value, BridgeError> {
    let settings = melo_api::tone_diamond_settings()
        .iter()
        .map(|setting| {
            let label = TONE_DIAMOND_SETTING_LABELS
                .iter()
                .find(|(id, _)| *id == setting.id)
                .map(|(_, label)| *label)
                .ok_or_else(|| BridgeError::from(format!("no Score label for Tone Diamond point {}", setting.id)))?;
            Ok(serde_json::json!({
                "id": setting.id,
                "label": label,
                "point": { "x": setting.point.x, "y": setting.point.y },
            }))
        })
        .collect::<Result<Vec<_>, BridgeError>>()?;
    Ok(serde_json::json!({
        "generator_param_id": SYNTH_PARAM_GENERATOR_CENTS,
        "x_param_id": SYNTH_PARAM_TONE_DIAMOND_X,
        "y_param_id": SYNTH_PARAM_TONE_DIAMOND_Y,
        "settings": settings,
    }))
}

/// The Score's name for the change-indicator arrow head and its sentence
/// describing the head's construction. The Kernel states the head's numbers
/// (`melo_api::melo_staff_connector_glyph_v1_json`); the words are the
/// Score's (`KERN-003`, `KERN-012`).
const CHANGE_ARROW_HEAD_LABEL: &str = "Change-indicator arrow head";
const CHANGE_ARROW_HEAD_RULE: &str = "A solid (filled, black) triangular head whose apex sits at the arrow's `to` \
     endpoint centroid, 110 cents deep along the shaft direction and 60 cents to \
     either side at its base; the shaft is a straight 12-cent stroke from the \
     `from` endpoint centroid to the head. Heavier than the tonic indicator's \
     10-cent pen (owner ruling 2026-08-16). Head and shaft point in the model's \
     arrow direction (up = toward higher cents). The shaft length is a pure \
     function of the two endpoint ordinates and is never fixed by the glyph.";

/// The change-indicator arrow head as MeloPresto Score reads it: the
/// Kernel's numbers with the Score's name and sentence.
fn connector_glyph() -> Result<serde_json::Value, BridgeError> {
    let mut glyph: serde_json::Value = serde_json::from_str(&melo_api::melo_staff_connector_glyph_v1_json()?)
        .map_err(|error| BridgeError::from(error.to_string()))?;
    let fields = glyph.as_object_mut().ok_or_else(|| BridgeError::from("a connector glyph is a JSON object"))?;
    fields.insert("label".to_string(), serde_json::Value::from(CHANGE_ARROW_HEAD_LABEL));
    fields.insert("construction_rule".to_string(), serde_json::Value::from(CHANGE_ARROW_HEAD_RULE));
    Ok(glyph)
}

/// The semantic label role of the staff header's tonic pitch: the one painted
/// label whose pitch a person may edit (`header_pitch_edit`) and the one the
/// hit test answers for (`header_pitch_hit`). The Score names its own labels
/// (`KERN-012`).
const HEADER_PITCH_ROLE: &str = "staff-header-tonic-pitch";

/// The stored-configuration members that describe ONE staff rather than the
/// piece, and which may therefore differ between the parts of a single
/// document. Every other member is a piece-level musical fact that all
/// MeloPresto parts must agree on.
///
/// - `extent` is the staff's drawn frame position and height: display
///   geometry. Owner ruling 2026-08-22: the multi-part shared-state check
///   compares the state with extent omitted. Tonic ambit is one song-wide
///   melody fact and remains in the shared comparison. Classifying a member
///   here is what keeps a new per-staff member from being discovered by an
///   export failure later.
const PER_STAFF_FIELDS: [&str; 1] = ["extent"];

/// A newly added staff inherits the existing staff's shared musical facts and
/// keeps its own per-staff members (`PER_STAFF_FIELDS`). Both configurations
/// are validated by the Kernel; the result is the Kernel's own serialization.
fn inherit_staff_configuration(source_json: &str, local_json: &str) -> Result<String, BridgeError> {
    let mut source: serde_json::Value = serde_json::from_str(&melo_api::melo_staff_stored_configuration_v3_json(source_json)?)
        .map_err(|error| BridgeError::from(error.to_string()))?;
    let local: serde_json::Value = serde_json::from_str(&melo_api::melo_staff_stored_configuration_v3_json(local_json)?)
        .map_err(|error| BridgeError::from(error.to_string()))?;
    for field in PER_STAFF_FIELDS {
        match local.get(field) {
            Some(value) => { source[field] = value.clone(); }
            None => { source.as_object_mut().ok_or_else(|| BridgeError::from("a staff configuration is an object"))?.remove(field); }
        }
    }
    Ok(melo_api::melo_staff_stored_configuration_v3_json(&source.to_string())?)
}

/// The measured ink and touch point of a painted label, in host coordinates:
/// `{"ink":[left,top,width,height],"point":[x,y]}`, nothing else.
fn label_geometry(geometry: &serde_json::Value) -> Result<([f64; 4], [f64; 2]), BridgeError> {
    fn numbers<const N: usize>(value: Option<&serde_json::Value>, name: &str) -> Result<[f64; N], BridgeError> {
        let items = value
            .and_then(|value| value.as_array())
            .filter(|items| items.len() == N)
            .ok_or_else(|| BridgeError::from(format!("The pitch label's {name} must be {N} numbers.")))?;
        let mut out = [0.0; N];
        for (slot, item) in out.iter_mut().zip(items) {
            *slot = item.as_f64().ok_or_else(|| BridgeError::from(format!("The pitch label's {name} must be {N} numbers.")))?;
        }
        Ok(out)
    }
    let object = geometry
        .as_object()
        .ok_or_else(|| BridgeError::from("The pitch label's measured geometry must be an object with ink and point."))?;
    if let Some(unknown) = object.keys().find(|key| *key != "ink" && *key != "point") {
        return Err(BridgeError::from(format!("The pitch label's measured geometry has an unknown member: {unknown}.")));
    }
    Ok((numbers::<4>(object.get("ink"), "ink")?, numbers::<2>(object.get("point"), "point")?))
}

/// Whether a touch lands on the painted tonic pitch label of the staff
/// header: the Score's hit test on its own painted label. Only the header
/// tonic pitch is editable; any other role (key-change annotations) is never
/// a hit. A label the Kernel does not have is an error, then non-finite
/// geometry is an error, then the point must lie in a visible rectangle
/// (edges included).
fn header_pitch_hit(state_json: &str, role: &str, period_index: i32, geometry: &serde_json::Value) -> Result<serde_json::Value, BridgeError> {
    let (ink, point) = label_geometry(geometry)?;
    if role != HEADER_PITCH_ROLE {
        return Ok(serde_json::Value::Bool(false));
    }
    melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(state_json, period_index)?;
    let [left, top, width, height] = ink;
    if !ink.iter().chain(point.iter()).all(|value| value.is_finite())
        || !(left + width).is_finite() || !(top + height).is_finite() {
        return Err(BridgeError::from("The pitch label's measured geometry must be finite."));
    }
    Ok(serde_json::Value::Bool(
        width > 0.0 && height > 0.0
            && point[0] >= left && point[0] <= left + width
            && point[1] >= top && point[1] <= top + height,
    ))
}

// ---------------------------------------------------------------------------
// MeloPresto Score's editing behaviour (`KERN-012`): keyboard stepping, the
// change panel's option list, and applying one panel choice. The Kernel keeps
// what a notation change means (the resulting state, frames, staff lines and
// indicators); this crate decides which pitch a key press selects, which
// choices the panel offers, and which words refuse a bad choice. Everything
// below calls `melo-api` only; the sentences are the Score's (`KERN-003`).
// ---------------------------------------------------------------------------

/// Read the pitch name a person typed on the header pitch label. Which signs
/// the Score accepts is the Score's own list (`KERN-012`): surrounding spaces
/// are ignored, the letter may be lower case, `b` and `♭` lower and `#` and
/// `♯` raise by one, `bb`, `♭♭` and `𝄫` lower and `##`, `♯♯`, `x` and `𝄪`
/// raise by two, `♮` or nothing leaves the letter natural, and a signed whole
/// octave follows (Middle C = C4). The reply is `{"step","alter","octave"}`;
/// `melo-api` decides whether that names a pitch (a letter A to G, an octave
/// whose pitch has a finite frequency) when the edit uses it.
fn read_typed_pitch_name(text: &str) -> Result<serde_json::Value, BridgeError> {
    let mut chars = text.trim().chars();
    let step = chars
        .next()
        .ok_or_else(|| BridgeError::from("Enter a pitch name, for example C4. Middle C = C4."))?
        .to_ascii_uppercase();
    let rest = chars.as_str();
    let split = rest
        .find(|ch: char| ch == '-' || ch.is_ascii_digit())
        .ok_or_else(|| BridgeError::from("A pitch name needs an octave. Middle C = C4."))?;
    let (accidental, octave) = rest.split_at(split);
    let alter = match accidental {
        "" | "♮" => 0,
        "#" | "♯" => 1,
        "b" | "♭" => -1,
        "##" | "♯♯" | "x" | "𝄪" => 2,
        "bb" | "♭♭" | "𝄫" => -2,
        _ => return Err(BridgeError::from("Use a natural, single accidental or double accidental pitch name.")),
    };
    let octave = octave.parse::<i32>().map_err(|_| BridgeError::from("Invalid octave. Middle C = C4."))?;
    Ok(serde_json::json!({"step": step.to_string(), "alter": alter, "octave": octave}))
}

/// A score time later than the request's own time and than every key change
/// of its reference timeline: one whole note after the latest of them.
fn time_after_every_key_change(request: &serde_json::Value) -> Result<serde_json::Value, BridgeError> {
    let ceiling = |time: &serde_json::Value| -> Result<i128, BridgeError> {
        let numerator = time["numerator"].as_i64().ok_or_else(|| BridgeError::from("A score time needs an integer numerator."))?;
        let denominator = time["denominator"]
            .as_u64()
            .filter(|value| *value > 0)
            .ok_or_else(|| BridgeError::from("A score time needs a positive denominator."))?;
        Ok((i128::from(numerator) + i128::from(denominator) - 1).div_euclid(i128::from(denominator)))
    };
    let mut latest = ceiling(&request["at"])?;
    let events = request["reference_timeline"]["events"]
        .as_array()
        .ok_or_else(|| BridgeError::from("The reference timeline needs a list of key changes."))?;
    for event in events {
        latest = latest.max(ceiling(&event["at"])?);
    }
    let after = i64::try_from(latest + 1).map_err(|_| BridgeError::from("The score has no time after its last key change."))?;
    Ok(serde_json::json!({"numerator": after, "denominator": 1}))
}

/// The header pitch edit: a person types a pitch name on the staff header's
/// tonic pitch label, and the piece's initial Reference Pitch changes so that
/// the header's tonic is named by it; the key changes stay as they are. The
/// reply is the edited reference timeline, which the Score commits only after
/// every affected staff and linked part has validated against it.
///
/// `melo-api` states each fact: the label's pitch name and the tonic's lattice
/// identity (`melo_staff_state_v1_tonic_pitch_label_in_period_json`), the
/// state's Reference Pitch identity, whose displacement is the key changes in
/// effect at the state's time (`melo_staff_state_v1_reference_identity_json`),
/// and the pitch name at a displacement from the typed one
/// (`spelled_pitch_at_displacement_json`). The new initial pitch name lies
/// the tonic's identity and the key changes' displacement below the typed
/// name. Typing the label's own pitch name changes nothing: the label may name
/// a microtonal pitch, and re-entering it must not respell the timeline.
/// `melo_staff_relative_key_edit_v3_json`, given a zero interval at a time
/// that holds no key change, checks the edited timeline through its last key
/// change and returns it unchanged in the Kernel's own serialization.
fn header_pitch_edit(request: &serde_json::Value, role: &str, period_index: i32, typed: &str) -> Result<String, BridgeError> {
    if role != HEADER_PITCH_ROLE {
        return Err(BridgeError::from(
            "Only a staff-header tonic-pitch label can edit the initial pitch. Key-change pitch annotations are read-only.",
        ));
    }
    let parse = |json: String| -> Result<serde_json::Value, BridgeError> {
        serde_json::from_str(&json).map_err(|error| BridgeError::from(error.to_string()))
    };
    let state = request.to_string();
    let label = parse(melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(&state, period_index)?)?;
    let target = read_typed_pitch_name(typed)?;
    let unchanged_after = time_after_every_key_change(request)?.to_string();
    let no_interval = r#"{"nPer":0,"nGen":0}"#;
    if ["step", "alter", "octave"].iter().all(|field| target[*field] == label[*field]) {
        return Ok(melo_api::melo_staff_relative_key_edit_v3_json(&state, &unchanged_after, no_interval)?);
    }
    let identity = parse(melo_api::melo_staff_state_v1_reference_identity_json(&state)?)?;
    let below = |field: &str| -> Result<i32, BridgeError> {
        let whole = |value: &serde_json::Value| {
            value.as_i64().ok_or_else(|| BridgeError::from("A lattice identity needs whole periods and generators."))
        };
        let sum = whole(&identity["displacement"][field])? + whole(&label[field])?;
        i32::try_from(-sum).map_err(|_| BridgeError::from("The edited initial pitch lies outside the lattice coordinate range."))
    };
    let initial = parse(melo_api::spelled_pitch_at_displacement_json(&target.to_string(), below("nPer")?, below("nGen")?)?)?;
    let mut edited = request.clone();
    edited["reference_timeline"]["initial"] = initial;
    Ok(melo_api::melo_staff_relative_key_edit_v3_json(&edited.to_string(), &unchanged_after, no_interval)?)
}

/// One keyboard step is strictly beyond the current height by more than this
/// many cents, and two candidates closer than this are the same distance.
const STEP_EPSILON_CENTS: f64 = 1e-6;

/// The note-class vocabulary the lattice step searches: the Kernel's whole
/// note-class range.
fn lattice_classes() -> Vec<i32> {
    melo_api::canonical_note_class_catalog()
        .into_iter()
        .map(|(n_gen, _)| n_gen)
        .collect()
}

fn read_note(value: &serde_json::Value) -> Result<(i32, i32), BridgeError> {
    let coordinate = |field: &str| {
        value[field]
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
    };
    match (coordinate("nPer"), coordinate("nGen")) {
        (Some(n_per), Some(n_gen)) => Ok((n_per, n_gen)),
        _ => Err(BridgeError::from("step_pitch needs current (a note with integer nPer and nGen)")),
    }
}

fn pitch_hit(
    state: &str,
    cents: f64,
    identity: Option<(i32, i32)>,
) -> Result<serde_json::Value, BridgeError> {
    let current = match identity {
        Some((n_per, n_gen)) => serde_json::json!({"nPer": n_per, "nGen": n_gen}).to_string(),
        None => "null".to_string(),
    };
    let json = melo_api::melo_staff_state_v1_nearest_pitch_json(state, cents, &current, "null")?;
    serde_json::from_str(&json).map_err(|error| BridgeError::from(error.to_string()))
}

/// The next pitch up or down from `current`: by one period, by one step of the
/// placed collection, or by the nearest realizable lattice pitch. Strictly in
/// the asked direction, never the current pitch itself.
fn step_pitch(request: &serde_json::Value, state: &str) -> Result<serde_json::Value, BridgeError> {
    let up = request["up"]
        .as_bool()
        .ok_or_else(|| BridgeError::from("step_pitch needs up (bool)"))?;
    let domain = request["domain"]
        .as_str()
        .ok_or_else(|| BridgeError::from("step_pitch needs domain (lattice|collection|period)"))?;
    let (current_n_per, current_n_gen) = read_note(&request["current"])?;
    if !["lattice", "collection", "period"].contains(&domain) {
        return Err(BridgeError::from(format!(
            "unknown step domain {domain:?} (lattice | collection | period)"
        )));
    }
    melo_api::melo_staff_state_v1_validate_json(state)?;
    let here = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(
        state,
        current_n_per,
        current_n_gen,
    )?;
    if domain == "period" {
        let n_per = current_n_per.wrapping_add(if up { 1 } else { -1 });
        let cents = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(
            state,
            n_per,
            current_n_gen,
        )?;
        return pitch_hit(state, cents, Some((n_per, current_n_gen)));
    }
    let metrics: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_state_v1_staff_metrics_json(state)?)
            .map_err(|error| BridgeError::from(error.to_string()))?;
    let period = metrics["period_cents"]
        .as_f64()
        .ok_or_else(|| BridgeError::from("the staff metrics carry no period"))?;
    // The placed collection in the Kernel's own front order: members that
    // sound at the same height are one stack, listed front to back.
    let collection: Vec<i32> = if domain == "collection" {
        let stacks: serde_json::Value =
            serde_json::from_str(&melo_api::melo_staff_state_v1_scale_dots_json(state)?)
                .map_err(|error| BridgeError::from(error.to_string()))?;
        stacks
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|stack| stack["front_to_back"].as_array().into_iter().flatten())
            .filter_map(|n_gen| n_gen.as_i64().and_then(|n| i32::try_from(n).ok()))
            .collect()
    } else {
        lattice_classes()
    };
    // Candidates: every class in the periods around the current note; keep
    // the nearest strictly beyond the current height.
    let mut best: Option<(f64, f64)> = None; // (distance, cents)
    let mut tied: Vec<(i32, i32)> = Vec::new(); // (nPer, nGen) at the best distance
    for class in &collection {
        let base = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(state, 0, *class)?;
        let around = ((here - base) / period).round() as i32;
        for delta in -1..=1 {
            let n_per = around + delta;
            let cents = base + f64::from(n_per) * period;
            let beyond = if up {
                cents > here + STEP_EPSILON_CENTS
            } else {
                cents < here - STEP_EPSILON_CENTS
            };
            if !beyond {
                continue;
            }
            let distance = (cents - here).abs();
            match best {
                Some((best_distance, _))
                    if (distance - best_distance).abs() <= STEP_EPSILON_CENTS =>
                {
                    tied.push((n_per, *class));
                }
                Some((best_distance, _)) if distance > best_distance => {}
                _ => {
                    best = Some((distance, cents));
                    tied = vec![(n_per, *class)];
                }
            }
        }
    }
    let (_, cents) = best.ok_or_else(|| BridgeError::from("no realizable pitch in that direction"))?;
    let identity = if domain == "lattice" {
        // The Kernel decides which of the pitches at this height is meant.
        let hit = pitch_hit(state, cents, None)?;
        let n_per = hit["nPer"].as_i64().and_then(|n| i32::try_from(n).ok());
        let n_gen = hit["nGen"].as_i64().and_then(|n| i32::try_from(n).ok());
        n_per.zip(n_gen)
    } else {
        // Members at one height keep the Kernel's front order.
        tied.iter()
            .min_by_key(|(_, n_gen)| collection.iter().position(|member| member == n_gen))
            .copied()
    };
    let identity = identity.ok_or_else(|| BridgeError::from("no realizable pitch in that direction"))?;
    pitch_hit(state, cents, Some(identity))
}

/// The degree order of the state's placed collection: the tonic each mode
/// rotation selects. The Kernel orders the degrees at the canonical 700-cent
/// generator whatever the tuning or key, so the state is asked under the
/// default reference, where every note class has a conventional spelling.
fn degree_order(state: &serde_json::Value) -> Result<Vec<i32>, BridgeError> {
    let mut probe = state.clone();
    probe["reference_timeline"] = serde_json::from_str(
        &melo_api::melo_staff_default_reference_timeline_v1_json()?,
    )
    .map_err(|error| BridgeError::from(error.to_string()))?;
    let stacks: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_scale_dots_json(&probe.to_string())?,
    )
    .map_err(|error| BridgeError::from(error.to_string()))?;
    let members: usize = stacks
        .as_array()
        .into_iter()
        .flatten()
        .map(|stack| stack["front_to_back"].as_array().map_or(0, Vec::len))
        .sum();
    let mut order = Vec::with_capacity(members);
    for mode_rotation in 0..members {
        probe["configuration"]["mode_rotation"] = serde_json::json!(mode_rotation);
        let label: serde_json::Value = serde_json::from_str(
            &melo_api::melo_staff_state_v1_tonic_pitch_label_json(&probe.to_string())?,
        )
        .map_err(|error| BridgeError::from(error.to_string()))?;
        let n_gen = label["nGen"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| BridgeError::from("the tonic label carries no nGen"))?;
        order.push(n_gen);
    }
    Ok(order)
}

/// An interval cycle the change panel offers: its catalogue name and its
/// interval labels.
struct CatalogueCycle {
    name: String,
    labels: Vec<String>,
}

fn catalogue_cycle(scale_json: &str, name: Option<&str>) -> Result<CatalogueCycle, BridgeError> {
    let scale: serde_json::Value =
        serde_json::from_str(scale_json).map_err(|error| BridgeError::from(error.to_string()))?;
    let labels = scale["cycle"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|interval| interval["name"].as_str().unwrap_or("?").to_string())
        .collect();
    let name = name
        .or_else(|| scale["name"].as_str())
        .unwrap_or("unnamed")
        .to_string();
    Ok(CatalogueCycle { name, labels })
}

/// The interval cycles the change panel offers, in the order it lists them.
fn cycle_catalogue() -> Result<Vec<CatalogueCycle>, BridgeError> {
    Ok(vec![
        catalogue_cycle(&melo_api::scale_diatonic_json(), None)?,
        catalogue_cycle(&melo_api::scale_major_pentatonic_json(), None)?,
        catalogue_cycle(&melo_api::scale_harmonic_minor_json(), None)?,
        catalogue_cycle(
            &melo_api::scale_from_interval_labels_json(
                r#"["m2","A2","m2","M2","m2","A2","m2"]"#,
            )?,
            Some("double-harmonic-minor"),
        )?,
        catalogue_cycle(&melo_api::scale_blues_hexatonic_json(), None)?,
    ])
}

fn labeled_members(n_gens: &[i32], pack_id: &str) -> Result<Vec<serde_json::Value>, BridgeError> {
    n_gens
        .iter()
        .map(|n_gen| {
            Ok(serde_json::json!({
                "nGen": n_gen,
                "label": melo_api::note_class_display_label(*n_gen, pack_id)?,
            }))
        })
        .collect()
}

/// The change panel's choices for this state: a mode tonic, a collection
/// rotation, or a catalogue interval cycle, each with its resulting members,
/// labelled in the note-label pack `pack_id`.
fn state_change_options(state: &serde_json::Value, pack_id: &str) -> Result<serde_json::Value, BridgeError> {
    let text = state.to_string();
    melo_api::melo_staff_state_v1_validate_json(&text)?;
    melo_api::note_class_display_label(0, pack_id)?;
    let tonics = degree_order(state)?;
    let mode_rotation = state["configuration"]["mode_rotation"].as_u64().unwrap_or(0) as usize;
    let tonic = tonics.get(mode_rotation % tonics.len().max(1)).copied();
    let tonic_options = tonics
        .iter()
        .map(|n_gen| {
            Ok(serde_json::json!({
                "id": format!("mode:{n_gen}"),
                "nGen": n_gen,
                "current": Some(*n_gen) == tonic,
                "label": melo_api::note_class_display_label(*n_gen, pack_id)?,
            }))
        })
        .collect::<Result<Vec<_>, BridgeError>>()?;
    let current_rotation = state["configuration"]["collection_rotation"].as_i64();
    let mut rotations = Vec::new();
    for rotation in -17..=17_i32 {
        let mut candidate = state.clone();
        candidate["configuration"]["collection_rotation"] = serde_json::json!(rotation);
        // A rotation that carries a member outside the note-class range is not offered.
        let Ok(members) = degree_order(&candidate) else { continue };
        rotations.push(serde_json::json!({
            "id": format!("scale:rotation:{rotation}"),
            "current": current_rotation == Some(i64::from(rotation)),
            "members": labeled_members(&members, pack_id)?,
        }));
    }
    let mut cycles = Vec::new();
    for cycle in cycle_catalogue()? {
        let mut candidate = state.clone();
        candidate["configuration"]["scale"] = serde_json::json!(cycle.labels);
        let members = degree_order(&candidate).unwrap_or_default();
        let mut option = serde_json::json!({
            "id": format!("scale:cycle:{}", cycle.name),
            "current": state["configuration"]["scale"] == serde_json::json!(cycle.labels),
            "label": cycle.name,
        });
        if !members.is_empty() {
            option["members"] = serde_json::Value::Array(labeled_members(&members, pack_id)?);
        }
        cycles.push(option);
    }
    Ok(serde_json::json!({
        "schema": "melo.state-change-options.v1",
        "tonics": tonic_options,
        "rotations": rotations,
        "cycles": cycles,
    }))
}

/// The complete new request after ONE change-panel choice (`mode:<nGen>`,
/// `scale:rotation:<r>`, `scale:cycle:<name>`); every field the choice does
/// not name is preserved. A key or binding choice, a foreign id and a result
/// outside the note-class range are refused in the Score's own words.
fn apply_state_change(
    state: &serde_json::Value,
    choice: &str,
) -> Result<serde_json::Value, BridgeError> {
    let text = state.to_string();
    melo_api::melo_staff_state_v1_validate_json(&text)?;
    let integer = |text: &str, what: &str| -> Result<i32, BridgeError> {
        text.parse::<i32>()
            .map_err(|_| BridgeError::from(format!("state change {what} '{text}' is not an integer")))
    };
    let mut new = state.clone();
    match choice.split(':').collect::<Vec<_>>().as_slice() {
        ["mode", n_gen] => {
            let n_gen = integer(n_gen, "tonic")?;
            let index = degree_order(state)?
                .iter()
                .position(|member| *member == n_gen)
                .ok_or_else(|| BridgeError::from(format!("nGen {n_gen} is not a member of the placed collection")))?;
            new["configuration"]["mode_rotation"] = serde_json::json!(index);
        }
        ["key", ..] | ["bind", ..] => {
            return Err(BridgeError::from("Edit the canonical initial spelling or a separate relative key event; an effective reference cannot be assigned."));
        }
        ["scale", "rotation", rotation] => {
            let rotation = integer(rotation, "collection rotation")?;
            new["configuration"]["collection_rotation"] = serde_json::json!(rotation);
        }
        ["scale", "cycle", name] => {
            let cycle = cycle_catalogue()?
                .into_iter()
                .find(|cycle| cycle.name == *name)
                .ok_or_else(|| BridgeError::from(format!("unknown interval cycle '{name}'")))?;
            new["configuration"]["scale"] = serde_json::json!(cycle.labels);
        }
        _ => return Err(BridgeError::from(format!("unknown state change '{choice}'"))),
    }
    // The Kernel serializes the request, in its own field order, and checks
    // the edited configuration against the note-class range.
    let curves = match state.get("generator_trajectories") {
        Some(curves) => curves.to_string(),
        None => "[]".to_string(),
    };
    let serialized = melo_api::melo_staff_request_at_v3_json(
        &new.to_string(),
        &curves,
        &state["at"].to_string(),
    )?;
    melo_api::melo_staff_state_v1_tonic_cents_above_do(&serialized)?;
    serde_json::from_str(&serialized).map_err(|error| BridgeError::from(error.to_string()))
}

/// The MIDI keys MeloPresto Score plays and exports a note with. The Kernel
/// states a note's conventional key number with no limit (`KERN-022`); here,
/// where the key number becomes a MIDI key (`KERN-013`), a key outside this
/// range is refused.
const MIDI_KEYS: std::ops::RangeInclusive<i64> = 0..=127;

/// MeloPresto Score's instrument table writes the whole MIDI key range when
/// an instrument states no range of its own.
const SCORE_NO_RANGE: (i32, i32) = (0, 127);

/// A sounding pitch as MeloPresto Score reads it: the Kernel's conventional
/// key number becomes the MIDI key `midi_key`, refused outside [`MIDI_KEYS`].
fn score_sounding_pitch(reply: Result<String, melo_api::ApiError>) -> Result<serde_json::Value, BridgeError> {
    let mut pitch: serde_json::Value =
        serde_json::from_str(&reply?).map_err(|error| BridgeError::from(error.to_string()))?;
    let fields = pitch.as_object_mut().ok_or_else(|| BridgeError::from("a sounding pitch is a JSON object"))?;
    let key = fields
        .remove("key_number")
        .and_then(|key| key.as_i64())
        .ok_or_else(|| BridgeError::from("a sounding pitch states its key number"))?;
    if !MIDI_KEYS.contains(&key) {
        let (n_per, n_gen) = (fields["nPer"].clone(), fields["nGen"].clone());
        let message = format!(
            "sounding pitch of ({n_per}, {n_gen}) projects to MIDI key {key}, outside {}..={}",
            MIDI_KEYS.start(),
            MIDI_KEYS.end()
        );
        return Err(melo_api::ApiError::new(
            melo_api::ApiErrorCode::StaffSoundingPitchMidiKeyOutOfRange,
            [
                ("n_per", n_per),
                ("n_gen", n_gen),
                ("value", serde_json::json!(key)),
                ("min", serde_json::json!(MIDI_KEYS.start())),
                ("max", serde_json::json!(MIDI_KEYS.end())),
            ],
            message,
        )
        .into());
    }
    fields.insert("midi_key".to_string(), serde_json::json!(key));
    Ok(pitch)
}

/// The continuation of a held note as MeloPresto Score reads it. When the
/// held frequency is outside the MIDI keys, the refusal names the note with
/// the lowest nGen among those that sound the frequency exactly, whether the
/// Kernel found one note or several.
fn score_note_continuation(state: &str, frequency_hz: f64) -> Result<serde_json::Value, BridgeError> {
    let reply = melo_api::melo_staff_state_v1_note_continuation_json(state, frequency_hz);
    let first_exact = match &reply {
        Ok(text) => {
            let pitch: serde_json::Value =
                serde_json::from_str(text).map_err(|error| BridgeError::from(error.to_string()))?;
            let key = pitch["key_number"].as_i64().and_then(|key| i32::try_from(key).ok());
            match key {
                Some(key) if !MIDI_KEYS.contains(&i64::from(key)) => {
                    let candidates: Vec<serde_json::Value> = serde_json::from_str(
                        &melo_api::melo_staff_key_number_pitch_candidates_json(state, key)?,
                    )
                    .map_err(|error| BridgeError::from(error.to_string()))?;
                    candidates
                        .iter()
                        .filter(|candidate| candidate["frequency_hz"] == pitch["frequency_hz"])
                        .filter_map(|candidate| Some((candidate["nPer"].as_i64()?, candidate["nGen"].as_i64()?)))
                        .min_by_key(|(_, n_gen)| *n_gen)
                }
                _ => None,
            }
        }
        Err(error) if error.code() == melo_api::ApiErrorCode::StaffConventionalPitchAmbiguous => error
            .field("matches")
            .and_then(|matches| matches.get(0))
            .and_then(|first| Some((first.get(0)?.as_i64()?, first.get(1)?.as_i64()?))),
        Err(_) => None,
    };
    if let Some((n_per, n_gen)) = first_exact {
        let (n_per, n_gen) = (
            i32::try_from(n_per).map_err(|error| BridgeError::from(error.to_string()))?,
            i32::try_from(n_gen).map_err(|error| BridgeError::from(error.to_string()))?,
        );
        score_sounding_pitch(melo_api::melo_staff_state_v1_note_sounding_pitch_json(state, n_per, n_gen))?;
    }
    score_sounding_pitch(reply)
}

/// An instrument or vocal range MeloPresto Score plays is a pair of MIDI
/// keys. The Kernel reads any key numbers; the bridge refuses a key outside
/// [`MIDI_KEYS`] whenever the Kernel answered or refused for a reason of the
/// range itself (inverted, or a centre with no name), as the range is
/// checked before those reasons.
fn score_range_checked(
    reply: Result<String, melo_api::ApiError>,
    low_key: i32,
    high_key: i32,
) -> Result<String, BridgeError> {
    use melo_api::ApiErrorCode as C;
    let range_reason = match &reply {
        Ok(_) => true,
        Err(error) => matches!(error.code(), C::StaffInstrumentRangeInverted | C::StaffInstrumentRangeCentreUnnamed),
    };
    if range_reason {
        for (name, value) in [("low_key", low_key), ("high_key", high_key)] {
            if !MIDI_KEYS.contains(&i64::from(value)) {
                return Err(melo_api::ApiError::new(
                    melo_api::ApiErrorCode::StaffInstrumentRangeKeyOutOfRange,
                    [
                        ("name", serde_json::json!(name)),
                        ("value", serde_json::json!(value)),
                        ("min", serde_json::json!(MIDI_KEYS.start())),
                        ("max", serde_json::json!(MIDI_KEYS.end())),
                    ],
                    format!("invalid declared instrument range {low_key}..{high_key}"),
                )
                .into());
            }
        }
    }
    Ok(reply?)
}

/// The aggregate dispatcher: one envelope, every Milestone-1 Kernel fact.
fn dispatch(text: &str) -> Result<serde_json::Value, BridgeError> {
    let request: serde_json::Value =
        serde_json::from_str(text).map_err(|error| BridgeError::from(format!("malformed request JSON: {error}")))?;
    let abi = request["abi"]
        .as_u64()
        .ok_or_else(|| BridgeError::from("request missing integer abi field"))?;
    if abi != u64::from(ABI_VERSION) {
        return Err(BridgeError::from(format!(
            "unsupported ABI version {abi}; this bridge speaks {ABI_VERSION}"
        )));
    }
    let op = request["op"]
        .as_str()
        .ok_or_else(|| BridgeError::from("request missing op field"))?;
    let state = || -> Result<String, BridgeError> { Ok(request["state"].to_string()) };
    // The note-label pack the reply's note labels are written in: MeloPresto
    // Score holds the score's current note-name set and names it in every
    // request whose reply carries note labels (owner decision 2026-11-27).
    let pack_id = || -> Result<&str, BridgeError> {
        request["pack_id"].as_str().ok_or_else(|| {
            BridgeError::from(format!("{op} needs pack_id, the note-label pack its labels are written in"))
        })
    };
    let parsed = |json: String| -> Result<serde_json::Value, BridgeError> {
        serde_json::from_str(&json).map_err(|error| BridgeError::from(error.to_string()))
    };
    let serialized_state = |json: String| -> Result<serde_json::Value, BridgeError> {
        // Preserve the Kernel serializer's canonical field order.  The fork
        // stores this complete string verbatim and never re-serializes or
        // constructs the musical state itself.
        Ok(serde_json::Value::String(json))
    };
    match op {
        "native_score_open" => native_score_input::open(&request),
        "native_score_receive" => native_score_input::receive(&request),
        "native_score_confirm" => native_score_input::confirm(&request),
        "native_score_match_staff" => native_score_input::match_staff(&request),
        "native_score_close" => native_score_input::close(&request),
        "chord_evidence_validate" => melo_api::chord_evidence_validate(
            &request["evidence"], request["name"].as_str().ok_or_else(|| BridgeError::from("missing chord name"))?,
            request.get("live"), request.get("offset").and_then(|v| v.as_str())).map_err(chord_evidence_refusal),
        "chord_bass_suffix_validate" => {
            // The whole name, read by the Kernel's one chord-name reader in
            // the pack MeloPresto Score writes chord names in.
            let name = request["name"].as_str().ok_or_else(|| BridgeError::from("missing chord name"))?;
            melo_api::chord_name_parse_json(name, CHORD_NAME_PACK)?;
            Ok(serde_json::Value::Bool(true))
        }
        "validate" => {
            melo_api::melo_staff_state_v1_validate_json(&state()?)?;
            Ok(serde_json::Value::Bool(true))
        }
        "staff_metrics" => parsed(melo_api::melo_staff_state_v1_staff_metrics_json(&state()?)?),
        "generator_range" => parsed(melo_api::melo_staff_generator_range_v1_json()),
        "tone_diamond_settings" => tone_diamond_settings(),
        "change_indicator" => {
            // Milestone 5: old/new MeloStaffStateV2 in, the Kernel's
            // ready-to-paint change-indicator terrain out (owner notation
            // rulings 2026-08-16); the fork never diffs states itself.
            let old_state = request
                .get("old_state")
                .ok_or_else(|| BridgeError::from("change_indicator needs old_state"))?;
            let new_state = request
                .get("new_state")
                .ok_or_else(|| BridgeError::from("change_indicator needs new_state"))?;
            parsed(melo_api::melo_staff_change_indicator_v1_json(
                &old_state.to_string(),
                &new_state.to_string(),
                pack_id()?,
            )?)
        }
        "connector_glyph" => connector_glyph(),
        // The note-label packs the Kernel holds, by id: the note-name sets a
        // MeloPresto Score user may choose for a score (owner decision
        // 2026-11-27). Score holds which is current.
        "note_label_pack_ids" => Ok(serde_json::json!(melo_api::note_label_pack_ids())),
        // A note-label pack's display name, which MeloPresto Score shows for
        // that set where a user chooses one (owner answer 1a, 2026-11-27).
        "note_label_pack_display_name" => Ok(serde_json::json!(melo_api::note_label_pack_display_name(
            request["pack_id"].as_str().ok_or_else(|| {
                BridgeError::from("note_label_pack_display_name needs pack_id, the note-label pack to name")
            })?,
        )?)),
        "scale_dot_labels" => parsed(melo_api::melo_staff_state_v1_scale_dot_labels_json(
            &state()?,
            pack_id()?,
            request["lower_cents"].as_f64().ok_or_else(|| BridgeError::from("scale_dot_labels needs lower_cents"))?,
            request["upper_cents"].as_f64().ok_or_else(|| BridgeError::from("scale_dot_labels needs upper_cents"))?,
        )?),
        "scale_dots" => parsed(melo_api::melo_staff_state_v1_scale_dots_json(&state()?)?),
        "nearest_pitch" => {
            let target = request["target_cents"]
                .as_f64()
                .ok_or_else(|| BridgeError::from("nearest_pitch needs target_cents"))?;
            parsed(melo_api::melo_staff_state_v1_nearest_pitch_json(
                &state()?,
                target,
                &request["current"].to_string(),
                &request["notehead_class"].to_string(),
            )?)
        }
        "step_pitch" => {
            // Milestone 6: keyboard pitch editing on a MeloStaff moves on the
            // lattice through the Kernel — one op, three domains.
            step_pitch(&request, &state()?)
        }
        "state_change_options" => state_change_options(&request["state"], pack_id()?),
        "header_pitch_edit" => serialized_state(header_pitch_edit(
            &request["state"],
            request["role"].as_str().ok_or_else(|| BridgeError::from("header_pitch_edit needs the semantic label role"))?,
            request["period_index"].as_i64().and_then(|value| i32::try_from(value).ok()).ok_or_else(|| BridgeError::from("header_pitch_edit needs a valid period index"))?,
            request["pitch"].as_str().ok_or_else(|| BridgeError::from("header_pitch_edit needs a pitch name; Middle C = C4"))?,
        )?),
        "header_pitch_hit" => header_pitch_hit(
            &state()?,
            request["role"].as_str().ok_or_else(|| BridgeError::from("header_pitch_hit needs the semantic label role"))?,
            request["period_index"].as_i64().and_then(|value| i32::try_from(value).ok()).ok_or_else(|| BridgeError::from("header_pitch_hit needs a valid period index"))?,
            &request["geometry"],
        ),
        "relative_key_edit" => serialized_state(melo_api::melo_staff_relative_key_edit_v3_json(
            &state()?, &request["at"].to_string(), &request["interval"].to_string(),
        )?),
        "relative_key_editor" => serialized_state(melo_api::melo_staff_relative_key_editor_v3_json(
            &request["source_state"].to_string(), &state()?, &request["at"].to_string(),
            match request.get("expression") {
                Some(serde_json::Value::String(text)) => Some(text.as_str()),
                None | Some(serde_json::Value::Null) => None,
                _ => return Err(BridgeError::from("relative_key_editor needs an interval expression, not an absolute pitch")),
            },
            pack_id()?,
        )?),
        "default_reference_timeline" => serialized_state(melo_api::melo_staff_default_reference_timeline_v1_json()?),
        "default_staff_configuration" => serialized_state(melo_api::melo_staff_default_configuration_v3_json()?),
        "staff_request" => serialized_state(melo_api::melo_staff_request_v3_json(
            &request["configurations"].to_string(), &request["reference_timeline"].to_string(), &request["at"].to_string(),
        )?),
        "staff_request_at" => serialized_state(melo_api::melo_staff_request_at_v3_json(
            &state()?, &request["curves"].to_string(), &request["at"].to_string(),
        )?),
        "staff_configuration" => {
            // MeloPresto Score sends either a staff request or a stored
            // configuration (`melostaff-v3`) as the state; `melo-api` reads
            // each form with its own function.
            if request["state"]["schema"].as_str() == Some("melostaff-v3") {
                serialized_state(melo_api::melo_staff_stored_configuration_v3_json(&state()?)?)
            } else {
                serialized_state(melo_api::melo_staff_configuration_v3_json(&state()?)?)
            }
        }
        "inherit_staff_configuration" => serialized_state(inherit_staff_configuration(&state()?, &request["local"].to_string())?),
        "validate_staff_context" => {
            // The save check is MeloPresto Score's (KERN-012): the Kernel says
            // whether the two contexts are the same; the Score refuses to save
            // a stale one and says why.
            if !melo_api::melo_staff_same_context_v3(&state()?, &request["expected"].to_string())? {
                return Err(BridgeError::from("A derived staff context disagrees with the composition's canonical reference or configuration history. Rebuild the context before saving."));
            }
            Ok(serde_json::Value::Bool(true))
        },
        "stored_staff_configuration" => serialized_state(melo_api::melo_staff_stored_configuration_v3_json(&state()?)?),
        "musicxml_reference_v5_xml" => serialized_state(melo_api::melo_musicxml_reference_timeline_v5_xml(&request["reference_timeline"].to_string())?),
        "musicxml_configuration_v5_xml" => serialized_state(melo_api::melo_musicxml_staff_configuration_v5_xml(
            &state()?, request.get("staff_number").map(|_| u32_arg(&request, "staff_number")).transpose()?,
            request["shared"].as_bool().unwrap_or(false),
        )?),
        "musicxml_reference_v5_json" => serialized_state(melo_api::melo_musicxml_reference_timeline_v5_json(request["xml"].as_str().ok_or_else(|| BridgeError::from("Missing XML fragment"))?)?),
        "musicxml_configuration_v5_json" => serialized_state(melo_api::melo_musicxml_staff_configuration_v5_json(request["xml"].as_str().ok_or_else(|| BridgeError::from("Missing XML fragment"))?)?),
        "apply_state_change" => {
            let choice = request["choice"]
                .as_str()
                .ok_or_else(|| BridgeError::from("apply_state_change needs a choice id"))?;
            apply_state_change(&request["state"], choice)
        }
        "frame_bands_for_melody" => {
            // Always return band metadata, including when elision is off.
            // The legacy frame operation returns only segments on that path.
            let token = request["declared_extent"].as_str().ok_or_else(|| {
                "frame_bands_for_melody needs a declared_extent token".to_string()
            })?;
            let options = if request["options"].is_null() {
                "{}".to_string()
            } else {
                request["options"].to_string()
            };
            parsed(melo_api::melo_staff_state_v1_frame_bands_json(
                &state()?,
                &request["melody"].to_string(),
                token,
                &options,
            )?)
        }
        "frame_for_melody" => {
            let token = request["declared_extent"]
                .as_str()
                .ok_or_else(|| BridgeError::from("frame_for_melody needs a declared_extent token"))?;
            // Milestone 8: an OPTIONAL `options` object on the same op.
            // Absent, null, or `elide_empty_periods` false -> today's
            // unbanded frame, byte for byte (the existing serializer, not a
            // re-encoding); true -> the banded frame. No new op, ABI 2.
            let options = &request["options"];
            let elide = options
                .as_object()
                .map(|object| {
                    object.get("elide_empty_periods") == Some(&serde_json::Value::Bool(true))
                })
                .unwrap_or(false);
            if options.is_null() || options.is_object() && !elide {
                if options.is_object() {
                    // Validate and execute the complete additive option
                    // contract on the unbanded path. Defaults serialize
                    // through the same frame type and remain byte-identical.
                    melo_api::melo_staff_frame_options_v1_validate_json(&options.to_string())?;
                    parsed(melo_api::melo_staff_state_v1_frame_with_options_json(
                        &state()?,
                        &request["melody"].to_string(),
                        token,
                        &options.to_string(),
                    )?)
                } else {
                    parsed(melo_api::melo_staff_state_v1_frame_json(
                        &state()?,
                        &request["melody"].to_string(),
                        token,
                    )?)
                }
            } else if options.is_object() {
                parsed(melo_api::melo_staff_state_v1_frame_bands_json(
                    &state()?,
                    &request["melody"].to_string(),
                    token,
                    &options.to_string(),
                )?)
            } else {
                Err(BridgeError::from("frame_for_melody options must be an object"))
            }
        }
        "align_section_frames" => parsed(melo_api::melo_staff_align_section_frames_json(
            &state()?,
            &request["sections"].to_string(),
            request["preserve_gaps"]
                .as_bool()
                .ok_or_else(|| BridgeError::from("preserve_gaps must be boolean"))?,
        )?),
        "ji_lines" => parsed(melo_api::melo_staff_state_v1_ji_lines_json(&state()?)?),
        "tonic_cents_above_do" => {
            let cents = melo_api::melo_staff_state_v1_tonic_cents_above_do(&state()?)?;
            finite_cents(cents)
        }
        "periodic_origins" => parsed(melo_api::melo_staff_state_v1_periodic_origins_json(
            &state()?,
        )?),
        "tonic_pitch_label" => {
            // Milestone 8 findings: an OPTIONAL integer `period_index` on the
            // same op selects the tonic instance of that frame period (its
            // octave number); absent -> today's period-0 label, byte for byte.
            let period = &request["period_index"];
            if period.is_null() {
                parsed(melo_api::melo_staff_state_v1_tonic_pitch_label_json(
                    &state()?,
                )?)
            } else {
                let index = period
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or_else(|| {
                        "tonic_pitch_label period_index must be an integer".to_string()
                    })?;
                parsed(
                    melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(
                        &state()?,
                        index,
                    )?,
                )
            }
        }
        "note_cents_above_extent_lower" => {
            let (n_per, n_gen) = lattice_args(&request)?;
            let cents = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(
                &state()?,
                n_per,
                n_gen,
            )?;
            finite_cents(cents)
        }
        "widen_extent" => {
            let (n_per, n_gen) = lattice_args(&request)?;
            serialized_state(melo_api::melo_staff_state_v1_widen_extent_json(
                &state()?,
                n_per,
                n_gen,
            )?)
        }
        "fit_extent" => {
            let melody = request
                .get("melody")
                .ok_or_else(|| BridgeError::from("fit_extent requires melody"))?;
            serialized_state(melo_api::melo_staff_state_v1_fit_extent_json(
                &state()?,
                &serde_json::to_string(melody).map_err(|error| BridgeError::from(error.to_string()))?,
            )?)
        }
        "retune_generator" => {
            let generator = request["generator_cents"]
                .as_f64()
                .ok_or_else(|| BridgeError::from("retune_generator needs generator_cents"))?;
            serialized_state(melo_api::melo_staff_state_v1_retune_generator_json(
                &state()?,
                generator,
            )?)
        }
        "default_instrument_extent" => {
            let low_key = integer_arg(&request, "low_key")?;
            let high_key = integer_arg(&request, "high_key")?;
            let range = ((low_key, high_key) != SCORE_NO_RANGE).then_some((low_key, high_key));
            serialized_state(score_range_checked(
                melo_api::melo_staff_state_v1_default_instrument_extent_json(&state()?, range),
                low_key,
                high_key,
            )?)
        }
        "default_vocal_extent" => {
            let low_key = integer_arg(&request, "low_key")?;
            let high_key = integer_arg(&request, "high_key")?;
            let role = request["role"]
                .as_str()
                .ok_or_else(|| BridgeError::from("default_vocal_extent role must be a string"))?;
            serialized_state(score_range_checked(
                melo_api::melo_staff_state_v1_default_vocal_extent_json(&state()?, low_key, high_key, role),
                low_key,
                high_key,
            )?)
        }
        "note_sounding_pitch" => {
            let (n_per, n_gen) = lattice_args(&request)?;
            score_sounding_pitch(melo_api::melo_staff_state_v1_note_sounding_pitch_json(
                &state()?,
                n_per,
                n_gen,
            ))
        }
        "vst3_profile_transaction" => {
            let slot = u32_arg(&request, "slot")?;
            let generation = u32_arg(&request, "generation")?;
            let sample_offset = u32_arg(&request, "sample_offset")?;
            parsed(melo_vst3_staff_profile::melo_staff_state_v1_vst3_profile_points_json(
                &state()?,
                slot,
                generation,
                sample_offset,
            )?)
        }
        "notehead_class" => {
            let n_gen = integer_arg(&request, "nGen")?;
            Ok(serde_json::Value::String(
                melo_api::melo_staff_state_v1_notehead_class(n_gen)?,
            ))
        }
        "songwide_tonic_ambit" => parsed(melo_api::melo_staff_songwide_tonic_ambit_v1_json(
            &request["spans"].to_string(),
        )?),
        "tonic_ambit" => parsed(melo_api::melo_staff_state_v1_tonic_ambit_json(
            &state()?,
            &request["melody"].to_string(),
        )?),
        "entry_from_standard_pitch" => {
            let step = request["step"]
                .as_str()
                .and_then(|text| text.chars().next())
                .ok_or_else(|| BridgeError::from("entry op needs a step letter"))?;
            let alter = integer_arg(&request, "alter")?;
            let octave = integer_arg(&request, "octave")?;
            score_sounding_pitch(melo_api::melo_staff_state_v1_note_from_standard_pitch_json(
                &state()?,
                step,
                alter,
                octave,
            ))
        }
        "reframe_note" => {
            let (n_per, n_gen) = lattice_args(&request)?;
            // The note is first refused if its own sounding pitch is outside
            // the MIDI keys in the source state.
            score_sounding_pitch(melo_api::melo_staff_state_v1_note_sounding_pitch_json(&state()?, n_per, n_gen))?;
            score_sounding_pitch(melo_api::melo_staff_reframe_note_json(
                &state()?, &request["target_state"].to_string(), n_per, n_gen,
            ))
        }
        "note_continuation" => {
            let frequency_hz = request["frequency_hz"]
                .as_f64()
                .ok_or_else(|| BridgeError::from("note_continuation needs frequency_hz"))?;
            score_note_continuation(&state()?, frequency_hz)
        }
        "transpose_note" => {
            let (n_per, n_gen) = lattice_args(&request)?;
            let steps = integer_arg(&request, "steps")?;
            let keys = integer_arg(&request, "keys")?;
            // The note is first refused if its own sounding pitch is outside
            // the MIDI keys.
            score_sounding_pitch(melo_api::melo_staff_state_v1_note_sounding_pitch_json(&state()?, n_per, n_gen))?;
            score_sounding_pitch(melo_api::melo_staff_state_v1_transpose_note_json(
                &state()?,
                n_per,
                n_gen,
                steps,
                keys,
            ))
        }
        "same_reference" => {
            let other = request.get("other_state")
                .ok_or_else(|| BridgeError::from("same_reference needs other_state"))?;
            Ok(serde_json::Value::Bool(melo_api::melo_staff_same_reference(
                &state()?, &other.to_string(),
            )?))
        }
        #[cfg(test)]
        "__panic_probe" => panic!("deliberate test panic"),
        other => Err(BridgeError::from(format!("unknown op {other:?}"))),
    }
}

fn integer_arg(request: &serde_json::Value, field: &str) -> Result<i32, BridgeError> {
    request[field]
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| BridgeError::from(format!("request missing integer {field} field")))
}

fn u32_arg(request: &serde_json::Value, field: &str) -> Result<u32, BridgeError> {
    request[field]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| BridgeError::from(format!("request missing unsigned 32-bit {field} field")))
}

fn lattice_args(request: &serde_json::Value) -> Result<(i32, i32), BridgeError> {
    Ok((integer_arg(request, "nPer")?, integer_arg(request, "nGen")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response_text(raw: *mut c_char) -> String {
        let text = unsafe { CStr::from_ptr(raw) }.to_str().unwrap().to_string();
        unsafe { melo_musescore_bridge_free(raw) };
        text
    }

    fn call(request: &str) -> serde_json::Value {
        serde_json::from_str(&raw(request)).unwrap()
    }

    const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{
        "scale": ["M2","m2","M2","M2","M2","m2","M2"],
        "collection_rotation": 0, "mode_rotation": 0,
        "generator_cents": 700.0, "period_cents": 1200.0,
        "embedding": {"large_steps": 5, "small_steps": 2},
        "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

    fn with_state(op: &str, extra: &str) -> String {
        let span = if op == "scale_dot_labels" { r#","lower_cents":0,"upper_cents":1200"# } else { "" };
        let extra = format!("{extra}{span}");
        format!(r#"{{"abi":2,"op":"{op}","state":{STATE}{extra}}}"#)
    }

    #[test]
    fn a_kernel_refusal_carries_its_code_and_fields_and_a_bridge_sentence_does_not() {
        // `error` stays the message MeloPresto Score shows; `code` and
        // `fields` come from `melo-api`.
        let refused = call(r#"{"abi":2,"op":"validate"}"#);
        let keys: Vec<&String> = refused.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["code", "error", "fields", "ok"]);
        assert!(!refused["code"].as_str().unwrap().is_empty());
        assert!(refused["fields"].is_object());
        assert!(refused["error"].as_str().unwrap().starts_with("A staff request needs"));
        assert_eq!(
            raw(r#"{"op":"validate"}"#),
            r#"{"error":"request missing integer abi field","ok":false}"#
        );
    }

    #[test]
    fn canonical_reference_edit_operations_preserve_scope_and_spelling() {
        let mut configuration: serde_json::Value = serde_json::from_str::<serde_json::Value>(STATE).unwrap()["configuration"].clone();
        configuration.as_object_mut().unwrap().remove("reference");
        configuration["schema"] = serde_json::json!("melostaff-v3");
        let mut state = serde_json::json!({
            "schema":"melostaff-request-v3", "configuration":configuration,
            "reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},
            "at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]
        });
        let edit = |state: &serde_json::Value, role: &str, pitch: &str| call(&serde_json::json!({"abi":2,"op":"header_pitch_edit","state":state,"role":role,"period_index":0,"pitch":pitch}).to_string());
        let changed = edit(&state, "staff-header-tonic-pitch", "Db4");
        assert_eq!(changed["ok"], true, "{changed}");
        let root: serde_json::Value = serde_json::from_str(changed["result"].as_str().unwrap()).unwrap();
        assert_eq!(root["initial"], serde_json::json!({"step":"E","alter":-1,"octave":4}));
        state["reference_timeline"] = root;
        assert_eq!(edit(&state, "key-change-pitch", "Db4")["ok"], false);
        assert_eq!(edit(&state, "staff-header-tonic-pitch", "64")["ok"], false);
        for (generator, interval) in [(700.0, serde_json::json!({"nPer":-1,"nGen":3})), (4800.0 / 7.0, serde_json::json!({"nPer":-4,"nGen":7})), (720.0, serde_json::json!({"nPer":-3,"nGen":5}))] {
            state["configuration"]["generator_cents"] = serde_json::json!(generator);
            state["initial_generator_cents"] = serde_json::json!(generator);
            let response = call(&serde_json::json!({"abi":2,"op":"relative_key_edit","state":state,"at":{"numerator":7,"denominator":8},"interval":interval}).to_string());
            assert_eq!(response["ok"], true, "{response}");
            let root: serde_json::Value = serde_json::from_str(response["result"].as_str().unwrap()).unwrap();
            assert_eq!(root["events"][0]["interval"], interval);
            assert_eq!(root["initial"], state["reference_timeline"]["initial"]);
        }
        let bad = call(&serde_json::json!({"abi":2,"op":"relative_key_edit","state":state,"at":{"numerator":7,"denominator":8},"interval":{"nPer":0,"nGen":1,"pitch":"E4"}}).to_string());
        assert_eq!(bad["ok"], false);
    }

    #[test]
    fn same_reference_compares_only_valid_reference_semantics() {
        let base: serde_json::Value = serde_json::from_str(STATE).unwrap();
        let compare = |a: &serde_json::Value, b: &serde_json::Value| {
            call(&serde_json::json!({"abi":2,"op":"same_reference","state":a,"other_state":b}).to_string())
        };
        let mut pitch=base.clone();
        pitch["reference_timeline"]["initial"]=serde_json::json!({"step":"A","alter":0,"octave":4});
        assert_eq!(compare(&base,&base)["result"],true);
        assert_eq!(compare(&base,&pitch)["result"],false);
        let mut unrelated=pitch.clone();
        unrelated["configuration"]["generator_cents"]=serde_json::json!(720.0);
        unrelated["initial_generator_cents"]=serde_json::json!(720.0);
        assert_eq!(compare(&pitch,&unrelated)["result"],true);
        let mut numeric=pitch.clone();numeric["reference"]=serde_json::json!({"reference-pitch":{"key_number":69}});
        assert_eq!(compare(&numeric,&pitch)["ok"],false);
        assert_eq!(compare(&pitch,&numeric)["ok"],false);
    }

    #[test]
    fn songwide_ambit_transports_spans_and_rejects_invalid_input() {
        let request = format!(r#"{{"abi":2,"op":"songwide_tonic_ambit","spans":[{{"state":{STATE},"duration":480,"melody":{{"notes":[{{"nPer":0,"nGen":-2}},{{"nPer":1,"nGen":-2}}]}}}}]}}"#);
        let result = call(&request);
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["result"], "tonic-bounded");
        assert_eq!(call(&request.replace("480", "0"))["ok"], false);
        assert_eq!(call(r#"{"abi":2,"op":"songwide_tonic_ambit","spans":[]}"#)["ok"], false);
    }

    #[test]
    fn shape_first_entry_crosses_the_bridge_without_changing_height() {
        for (shape, n_gen) in [("triangle-vertex-up", 6), ("triangle-vertex-down", -6)] {
            let result = call(&with_state(
                "nearest_pitch",
                &format!(r#", "target_cents":800, "notehead_class":"{shape}""#),
            ));
            assert_eq!(result["ok"], true, "{result}");
            assert_eq!(result["result"]["nGen"], n_gen);
            assert_eq!(result["result"]["cents_above_extent_lower"], 800.0);
        }
        let automatic = call(&with_state("nearest_pitch", r#", "target_cents":800"#));
        assert_eq!(automatic["ok"], true);
        assert_eq!(automatic["result"]["nGen"], -6);
        let bad = call(&with_state(
            "nearest_pitch",
            r#", "target_cents":800, "notehead_class":"star""#,
        ));
        assert_eq!(bad["ok"], false);
    }

    #[test]
    fn the_score_drives_the_parameters_the_synth_plug_in_registers() {
        use melo_synth_bridge::melo_synth::registry;
        assert_eq!(SYNTH_PARAM_GENERATOR_CENTS, registry::PARAM_GENERATOR_CENTS);
        assert_eq!(SYNTH_PARAM_TONE_DIAMOND_X, registry::PARAM_TONE_DIAMOND_X);
        assert_eq!(SYNTH_PARAM_TONE_DIAMOND_Y, registry::PARAM_TONE_DIAMOND_Y);
    }

    #[test]
    fn every_named_tone_diamond_point_has_a_score_label() {
        for setting in melo_api::tone_diamond_settings() {
            assert!(
                TONE_DIAMOND_SETTING_LABELS
                    .iter()
                    .any(|(id, _)| *id == setting.id),
                "no Score label for {}",
                setting.id
            );
        }
    }

    #[test]
    fn tone_diamond_settings_and_host_parameter_ids_answer_through_the_kernel() {
        let response = call(r#"{"abi":2,"op":"tone_diamond_settings"}"#);
        assert_eq!(response["ok"], true);
        let result = &response["result"];
        assert_eq!(result["generator_param_id"], 0x4A53_0020_u32);
        assert_eq!(result["x_param_id"], 0x4A53_0022_u32);
        assert_eq!(result["y_param_id"], 0x4A53_0023_u32);
        // The whole reply, as the Score fork reads it.
        assert_eq!(
            *result,
            serde_json::json!({
                "generator_param_id": 0x4A53_0020_u32,
                "x_param_id": 0x4A53_0022_u32,
                "y_param_id": 0x4A53_0023_u32,
                "settings": [
                    { "id": "max-consonance", "label": "Max Consonance", "point": { "x": 100.0, "y": 0.0 } },
                    { "id": "major-ji", "label": "Major JI", "point": { "x": 50.0, "y": 100.0 } },
                ],
            })
        );
        assert_eq!(result["settings"][0]["id"], "max-consonance");
        assert_eq!(result["settings"][0]["label"], "Max Consonance");
        assert_eq!(result["settings"][1]["label"], "Major JI");
        assert_eq!(result["settings"].as_array().unwrap().len(), 2);
        assert_eq!(result["settings"][0]["point"]["x"], 100.0);
        assert_eq!(result["settings"][0]["point"]["y"], 0.0);
        assert_eq!(result["settings"][1]["id"], "major-ji");
        assert_eq!(result["settings"][1]["point"]["x"], 50.0);
        assert_eq!(result["settings"][1]["point"]["y"], 100.0);
    }

    #[test]
    fn scale_dot_labels_answer_through_the_kernel() {
        // Ordered stack topology with one canonical-solfa name per
        // member; no side field (the fork's nGen-sign check owns that).
        let labeled = call(&with_state("scale_dot_labels", r#","pack_id":"melo-canonical-solfa""#));
        assert_eq!(labeled["ok"], true);
        let stacks = labeled["result"].as_array().unwrap();
        assert!(!stacks.is_empty());
        assert_eq!(stacks[0]["cents"], 0.0);
        assert_eq!(stacks[0]["members"][0]["nGen"], -2);
        assert_eq!(stacks[0]["members"][0]["label"], "Do₀");
        assert!(stacks[0]["members"][0].get("side").is_none());
        // A periodic class-only request is no longer a complete label request.
        let missing_span = call(&format!(r#"{{"abi":2,"op":"scale_dot_labels","state":{STATE},"pack_id":"melo-canonical-solfa"}}"#));
        assert_eq!(missing_span["ok"], false);
        // Malformed state stays a deterministic error envelope.
        let bad = call(r#"{"abi":2,"op":"scale_dot_labels","state":{"scale":[]},"pack_id":"melo-canonical-solfa"}"#);
        assert_eq!(bad["ok"], false);
    }

    #[test]
    fn the_note_label_packs_are_listed_by_id() {
        let packs = call(r#"{"abi":2,"op":"note_label_pack_ids"}"#);
        assert_eq!(packs["ok"], true, "{packs}");
        let ids: Vec<&str> = packs["result"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
        assert_eq!(ids[0], "melo-canonical-solfa");
        assert!(ids.contains(&"slendro") && ids.contains(&"jale-german"), "{packs}");
    }

    #[test]
    fn a_note_label_pack_is_named_by_its_display_name() {
        // Owner answer 1a (2026-11-27): MeloPresto Score's "Note-class
        // names:" box shows each set by its pack's display name.
        let slendro = call(r#"{"abi":2,"op":"note_label_pack_display_name","pack_id":"slendro"}"#);
        assert_eq!(slendro["ok"], true, "{slendro}");
        assert_eq!(slendro["result"], "Slendro");
        let jale = call(r#"{"abi":2,"op":"note_label_pack_display_name","pack_id":"jale-german"}"#);
        assert_eq!(jale["result"], "German Jale (M\u{fc}nnich)", "{jale}");
        let unknown = call(r#"{"abi":2,"op":"note_label_pack_display_name","pack_id":"no-such-pack"}"#);
        assert_eq!(unknown["ok"], false, "{unknown}");
        assert_eq!(unknown["code"], "labels.pack.unknown", "{unknown}");
        assert_eq!(unknown["error"], "unknown note-label pack: no-such-pack", "{unknown}");
        let missing = call(r#"{"abi":2,"op":"note_label_pack_display_name"}"#);
        assert_eq!(missing["ok"], false, "{missing}");
        assert_eq!(missing["error"], "note_label_pack_display_name needs pack_id, the note-label pack to name", "{missing}");
    }

    #[test]
    fn note_labels_are_written_in_the_requests_pack() {
        // Owner decision 2026-11-27: MeloPresto Score holds the score's
        // current note-name set and names it in every request whose reply
        // carries note labels; the bridge keeps no pack of its own.
        let jale = call(&with_state("scale_dot_labels", r#","pack_id":"jale-german""#));
        assert_eq!(jale["result"][0]["members"][0]["label"], "ja₀", "{jale}");
        assert_eq!(jale["result"][0]["members"][0]["name"], "Do");
        let slendro = call(&with_state("scale_dot_labels", r#","pack_id":"slendro""#));
        let labels: Vec<&str> = slendro["result"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|stack| stack["members"].as_array().unwrap())
            .map(|member| member["label"].as_str().unwrap())
            .collect();
        assert_eq!(&labels[..7], ["Ji₀", "Ro₀", "Lu₀", "Fa₀", "Ma₀", "Nem₀", "Ti₀"], "{slendro}");
        let options = call(&with_state("state_change_options", r#","pack_id":"slendro""#));
        assert_eq!(options["result"]["tonics"][5]["label"], "Nem", "{options}");
        assert_eq!(options["result"]["rotations"][0]["members"][0]["label"].as_str().is_some(), true);
        for op in ["scale_dot_labels", "state_change_options"] {
            let unknown = call(&with_state(op, r#","pack_id":"no-such-pack""#));
            assert_eq!(unknown["ok"], false, "{op}");
            assert_eq!(unknown["error"], "unknown note-label pack: no-such-pack", "{op}");
            assert_eq!(unknown["code"], "labels.pack.unknown", "{op}");
            let missing = call(&with_state(op, ""));
            assert_eq!(missing["ok"], false, "{op}");
            assert_eq!(missing["error"], format!("{op} needs pack_id, the note-label pack its labels are written in"), "{op}");
        }
        let change = call(&format!(r#"{{"abi":2,"op":"change_indicator","old_state":{STATE},"new_state":{STATE},"pack_id":"no-such-pack"}}"#));
        assert_eq!(change["error"], "unknown note-label pack: no-such-pack", "{change}");
        let change = call(&format!(r#"{{"abi":2,"op":"change_indicator","old_state":{STATE},"new_state":{STATE}}}"#));
        assert_eq!(change["error"], "change_indicator needs pack_id, the note-label pack its labels are written in", "{change}");
    }

    #[test]
    fn generator_range_answers_through_the_kernel() {
        // M3 owner correction (2026-08-14): the tuning control's bounds
        // are the Kernel's diatonic VTR, never a fork-side constant.
        let range = call(r#"{"abi":2,"op":"generator_range"}"#);
        assert_eq!(range["ok"], true);
        // Farey-exact endpoints (owner ruling 2026-08-15): 1200*4/7 and
        // 1200*3/5 — the 7-TET and 5-TET fifths, never rounded.
        assert_eq!(range["result"]["min_cents"], 1200.0 * 4.0 / 7.0);
        assert_eq!(range["result"]["max_cents"], 720.0);
    }

    #[test]
    fn staff_metrics_answers_through_the_kernel() {
        // M2 Phase 5: the fork's tuning label and dot spacing read the
        // generator/period widths from the Kernel, never from a fork-side
        // parse of the state JSON.
        let metrics = call(&with_state("staff_metrics", ""));
        assert_eq!(metrics["ok"], true);
        assert_eq!(metrics["result"]["generator_cents"], 700.0);
        assert_eq!(metrics["result"]["period_cents"], 1200.0);
        assert!(metrics["result"]["reference_frequency_hz"].as_f64().unwrap() > 0.0);
    }

    #[test]
    fn native_staff_gate_compares_shared_tuning_facts_and_refuses_mismatch() {
        let mut snapshot: melo_api::DtSnapshotDto =
            (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into();
        let state: serde_json::Value = serde_json::from_str(STATE).unwrap();
        let metrics: serde_json::Value = serde_json::from_str(
            &melo_api::melo_staff_state_v1_staff_metrics_json(STATE).unwrap()).unwrap();
        snapshot.tuning.reference_tone_hz = metrics["reference_frequency_hz"].as_f64().unwrap();
        let same = call(&serde_json::json!({"abi":2,"op":"native_score_match_staff",
            "snapshot":snapshot,"state":state}).to_string());
        assert_eq!(same["ok"], true, "{same}; source reference {}", snapshot.tuning.reference_tone_hz);
        let mut projected = snapshot.clone();
        projected.tuning.reference_tone_hz = (snapshot.tuning.reference_tone_hz as f32) as f64;
        let projected_reply = call(&serde_json::json!({"abi":2,"op":"native_score_match_staff",
            "snapshot":projected,"state":state}).to_string());
        assert_eq!(projected_reply["ok"], true, "{projected_reply}");
        let mut different = snapshot;
        different.tuning.reference_tone_hz = 400.0;
        let refused = call(&serde_json::json!({"abi":2,"op":"native_score_match_staff",
            "snapshot":different,"state":state}).to_string());
        assert_eq!(refused["ok"], false);
        assert!(refused["error"].as_str().unwrap().contains("reference_frequency_hz"));
    }

    #[test]
    fn abi_version_is_pinned() {
        assert_eq!(melo_musescore_bridge_abi_version(), 2);
    }

    #[test]
    fn aggregate_ops_answer_through_the_kernel() {
        let tonic = call(&with_state(
            "tonic_ambit",
            r#","melody":{"notes":[{"nPer":0,"nGen":-2},{"nPer":1,"nGen":-2}]}"#,
        ));
        assert_eq!(tonic["ok"], true);
        assert_eq!(tonic["result"], "tonic-bounded");
        let entry = call(&with_state(
            "entry_from_standard_pitch",
            r#", "step":"C","alter":0,"octave":4"#,
        ));
        assert_eq!(entry["ok"], true);
        assert_eq!(entry["result"]["nPer"], 1);
        assert_eq!(entry["result"]["nGen"], -2);
        // Staff-frame projection: C4 = (1,-2) sits on the lower Do of the
        // register-4 staff; G4 = (1,-1) sits 700 cents up.
        let c4 = call(&with_state(
            "note_cents_above_extent_lower",
            r#","nPer":1,"nGen":-2"#,
        ));
        assert_eq!(c4["ok"], true);
        assert!((c4["result"].as_f64().unwrap() - 0.0).abs() < 1e-9);
        let g4 = call(&with_state(
            "note_cents_above_extent_lower",
            r#","nPer":1,"nGen":-1"#,
        ));
        assert!((g4["result"].as_f64().unwrap() - 700.0).abs() < 1e-9);
    }

    #[test]
    fn null_pointer_is_a_deterministic_error() {
        let text = response_text(melo_musescore_bridge_request(std::ptr::null()));
        assert!(text.contains("null request pointer"));
    }

    #[test]
    fn malformed_utf8_is_a_deterministic_error() {
        let bytes: &[u8] = &[0xff, 0xfe, 0x00];
        let text = response_text(melo_musescore_bridge_request(bytes.as_ptr().cast()));
        assert!(text.contains("not valid UTF-8"));
    }

    #[test]
    fn malformed_json_is_a_deterministic_error() {
        let response = call("{not json");
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("malformed request JSON"));
    }

    #[test]
    fn unsupported_abi_version_is_rejected() {
        let response = call(r#"{"abi":1,"op":"validate","state":{}}"#);
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("unsupported ABI"));
    }

    #[test]
    fn panic_is_contained_at_the_boundary() {
        let response = call(r#"{"abi":2,"op":"__panic_probe"}"#);
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .contains("panic contained"));
    }

    #[test]
    fn repeated_allocate_free_cycles_hold() {
        for _ in 0..1000 {
            let response = call(&with_state("staff_metrics", ""));
            assert_eq!(response["ok"], true);
        }
        unsafe { melo_musescore_bridge_free(std::ptr::null_mut()) };
    }

    #[test]
    fn header_declares_exactly_the_three_roles() {
        let header = include_str!("../include/melo_musescore_bridge.h");
        for symbol in [
            "melo_musescore_bridge_abi_version",
            "melo_musescore_bridge_request",
            "melo_musescore_bridge_free",
        ] {
            assert!(header.contains(symbol), "header must declare {symbol}");
        }
        assert_eq!(header.matches("melo_musescore_bridge_").count() >= 3, true);
        assert!(
            !header.contains("MeloStaffStateV2"),
            "no Kernel types in the header"
        );
    }

    #[test]
    fn change_indicator_op_returns_the_kernel_terrain_through_abi_2() {
        // Milestone 5: old/new state in, ready-to-paint model out — the
        // owner's worked example (Do-mode -> La-mode with the old Do0 pitch
        // on La0): key arrow trumps, labels attached, no ABI bump.
        let mut before:serde_json::Value=serde_json::from_str(STATE).unwrap();
        before["reference_timeline"]["events"]=serde_json::json!([{"at":{"numerator":1,"denominator":1},"interval":{"nPer":-1,"nGen":3}}]);
        let old=before.to_string();
        let mut after=before;after["configuration"]["mode_rotation"]=serde_json::json!(5);after["at"]=serde_json::json!({"numerator":1,"denominator":1});
        let new=after.to_string();
        let request =
            format!(r#"{{"abi":2,"op":"change_indicator","old_state":{old},"new_state":{new},"pack_id":"melo-canonical-solfa"}}"#);
        let response = call(&request);
        assert_eq!(response["ok"], true, "{response}");
        let m = &response["result"];
        assert_eq!(m["schema"], "melo.change-indicator.v2");
        assert_eq!(m["kinds"], serde_json::json!(["key", "mode"]));
        let arrows = m["terrain"]["arrows"].as_array().unwrap();
        assert_eq!(arrows.len(), 1);
        assert_eq!(arrows[0]["trumps"], "mode");
        assert_eq!(arrows[0]["direction"], "up");
        assert_eq!(arrows[0]["to"]["label"], "La");
        // Malformed / unrecoverable inputs use the standard error envelope.
        let bad = call(
            r#"{"abi":2,"op":"change_indicator","old_state":{"nope":1},"new_state":{"nope":2},"pack_id":"melo-canonical-solfa"}"#,
        );
        assert_eq!(bad["ok"], false);
        let same = call(&format!(
            r#"{{"abi":2,"op":"change_indicator","old_state":{old},"new_state":{old},"pack_id":"melo-canonical-solfa"}}"#
        ));
        assert_eq!(same["result"]["kinds"], serde_json::json!([]));
        assert_eq!(melo_musescore_bridge_abi_version(), 2);
    }

    #[test]
    fn operations_the_score_never_sends_are_not_callable() {
        // KERN-006: a bridge operation MeloPresto Score never sends is not offered.
        for op in ["staff_lines", "extent_boundaries", "note_placement", "fallback_pitch", "musicxml_enrich_v5"] {
            let result = call(&with_state(op, r#","nPer":0,"nGen":-2,"musicxml":"<score-partwise/>","timeline":{}"#));
            assert_eq!(result["ok"], false, "{op}");
            assert!(result["error"].as_str().unwrap().contains("unknown op"), "{op}: {result}");
        }
    }

    #[test]
    fn the_save_check_refuses_a_stale_context_in_the_scores_own_words() {
        let same = call(&with_state("validate_staff_context", &format!(r#","expected":{STATE}"#)));
        assert_eq!(same["ok"], true, "{same}");
        assert_eq!(same["result"], true);
        let mut other: serde_json::Value = serde_json::from_str(STATE).unwrap();
        other["reference_timeline"]["initial"]["step"] = serde_json::json!("E");
        let stale = call(&with_state("validate_staff_context", &format!(r#","expected":{other}"#)));
        assert_eq!(stale["ok"], false);
        assert_eq!(stale["error"], "A derived staff context disagrees with the composition's canonical reference or configuration history. Rebuild the context before saving.");
        let unreadable = call(&with_state("validate_staff_context", r#","expected":{"schema":"melostaff-request-v3"}"#));
        assert_eq!(unreadable["ok"], false);
        assert_ne!(unreadable["error"], stale["error"]);
    }

    #[test]
    fn a_chord_name_whose_evidence_differs_from_the_score_is_refused_in_the_scores_own_words() {
        // `melo-api` says what differs; the sentence MeloPresto Score shows
        // is this bridge's (`KERN-012`).
        let evidence: serde_json::Value =
            serde_json::from_str(include_str!("../../melo-api/tests/fixtures/chord-evidence.json")).unwrap();
        let name = evidence["naming"]["name"].clone();
        let live: Vec<serde_json::Value> = evidence["observation"]["notes"].as_array().unwrap().iter().map(|p| serde_json::json!({
            "offset": "18", "duration": "1/2", "n_per": p["n_per"], "n_gen": p["n_gen"], "height": p["height"]
        })).collect();
        let request = |live: &[serde_json::Value], offset: Option<&str>| {
            let mut request = serde_json::json!({"abi": 2, "op": "chord_evidence_validate", "evidence": evidence, "name": name, "live": live});
            if let Some(offset) = offset {
                request["offset"] = serde_json::json!(offset);
            }
            call(&request.to_string())
        };
        const CHANGED: &str = "Generated chord name is stale: its sounding notes or bass changed. Review or regenerate the name.";
        let mut released = live.clone();
        released[0]["duration"] = serde_json::json!("1/4");
        let notes = request(&released, None);
        assert_eq!((&notes["code"], &notes["error"], &notes["fields"]), (&serde_json::json!("chord.evidence.notes_differ"), &serde_json::json!(CHANGED), &serde_json::json!({})));
        let mut reordered = live.clone();
        reordered[1]["height"] = serde_json::json!(1.0);
        let bass = request(&reordered, None);
        assert_eq!((&bass["code"], &bass["error"], &bass["fields"]), (&serde_json::json!("chord.evidence.bass_differs"), &serde_json::json!(CHANGED), &serde_json::json!({})));
        let moved = request(&live, Some("19"));
        assert_eq!(
            (&moved["code"], &moved["error"], &moved["fields"]),
            (&serde_json::json!("chord.evidence.offset_differs"), &serde_json::json!("Generated chord name is stale: moved from its evidence interval."), &serde_json::json!({"offset": "19"}))
        );
    }

    #[test]
    fn obsolete_absolute_enrichment_operation_is_not_callable() {
        let result = call(r#"{"abi":2,"op":"musicxml_enrich_v4","musicxml":"<score-partwise/>","timeline":{}}"#);
        assert_eq!(result["ok"], false);
        assert!(result["error"].as_str().unwrap().contains("unknown op"));
    }

    #[test]
    fn editing_ops_answer_through_the_kernel_at_abi_2() {
        // Milestone 6: step_pitch / state_change_options / apply_state_change.
        let step = call(&format!(
            r#"{{"abi":2,"op":"step_pitch","state":{STATE},"current":{{"nPer":1,"nGen":-2}},"up":true,"domain":"collection"}}"#
        ));
        assert_eq!(step["ok"], true, "{step}");
        assert_eq!(step["result"]["nGen"], 0, "C4 up a scale step is D4 (Re)");
        let options = call(&format!(
            r#"{{"abi":2,"op":"state_change_options","state":{STATE},"pack_id":"melo-canonical-solfa"}}"#
        ));
        assert_eq!(options["ok"], true, "{options}");
        assert_eq!(options["result"]["tonics"][5]["label"], "La");
        assert_eq!(options["result"]["tonics"][5]["id"], "mode:1");
        let applied = call(&format!(
            r#"{{"abi":2,"op":"apply_state_change","state":{STATE},"choice":"mode:1"}}"#
        ));
        assert_eq!(applied["ok"], true, "{applied}");
        assert_eq!(applied["result"]["configuration"]["mode_rotation"], 5);
        let bad = call(&format!(
            r#"{{"abi":2,"op":"apply_state_change","state":{STATE},"choice":"key:0:1"}}"#
        ));
        assert_eq!(
            bad["ok"], false,
            "key change without a bound reference is refused"
        );
        let bad_domain = call(&format!(
            r#"{{"abi":2,"op":"step_pitch","state":{STATE},"current":{{"nPer":1,"nGen":-2}},"up":true,"domain":"midi"}}"#
        ));
        assert_eq!(bad_domain["ok"], false);
        assert_eq!(ABI_VERSION, 2);
    }

    #[test]
    fn connector_glyph_op_reports_the_kernel_head_construction() {
        let response = call(r#"{"abi":2,"op":"connector_glyph"}"#);
        assert_eq!(response["ok"], true, "{response}");
        let g = &response["result"];
        assert_eq!(g["schema"], "melo.connector-glyph.v1");
        assert_eq!(g["slug"], "change-arrow-head");
        assert!(
            g["pen_cents"].as_f64().unwrap() > 10.0,
            "heavier than the tonic indicator pen (owner ruling 2026-08-16)"
        );
        assert!(g["head_height_cents"].as_f64().unwrap() > 0.0);
        assert!(g["head_half_width_cents"].as_f64().unwrap() > 0.0);
        assert_eq!(g["label"], "Change-indicator arrow head");
        let rule = g["construction_rule"].as_str().unwrap();
        for word in ["solid", "triang", "shaft", "cent", "endpoint"] {
            assert!(rule.contains(word), "construction rule names {word}: {rule}");
        }
    }

    #[test]
    fn retired_musicxml_fragment_operations_are_not_public_writers() {
        for op in ["musicxml_shared_state_v3_xml", "musicxml_staff_state_v3_xml", "musicxml_change_event_v3_xml"] {
            let response=call(&serde_json::json!({"abi":2,"op":op}).to_string());
            assert_eq!(response["ok"],false);
            assert!(response["error"].as_str().unwrap().contains("unknown"));
        }
    }

    #[test]
    fn note_sounding_pitch_answers_frequency_key_and_cents_through_abi_2() {
        // Milestone 7: the fork feeds playback from this answer only.
        let response = call(&with_state("note_sounding_pitch", r#","nPer":1,"nGen":-2"#));
        assert_eq!(response["ok"], true, "{response}");
        let r = &response["result"];
        assert_eq!(r["schema"], "melo.note-sounding-pitch.v2");
        assert_eq!(r["midi_key"], 60);
        assert!(r["cents_offset"].as_f64().unwrap().abs() < 1e-9);
        assert!((r["frequency_hz"].as_f64().unwrap() - 261.6255653005986).abs() < 1e-6);
        assert_eq!(r["reference_key_number"], 62);
        assert_eq!(r["anchor"], "explicit-reference");
        assert_eq!(r["step"], "C");
        assert_eq!(r["alter"], 0);
        assert_eq!(r["octave"], 4);
        // Out-of-range projection is an error envelope, not a clamped key.
        let far = call(&with_state("note_sounding_pitch", r#","nPer":6,"nGen":0"#));
        assert_eq!(far["ok"], false);
    }

    #[test]
    fn a_stated_tone_diamond_point_survives_every_reserialization_and_pulls_the_sounding_pitch() {
        let point = serde_json::json!({"x": 60.0, "y": 40.0});
        let mut configuration: serde_json::Value = serde_json::from_str::<serde_json::Value>(STATE).unwrap()["configuration"].clone();
        configuration["generator_cents"] = serde_json::json!(696.5);
        configuration["tone_diamond"] = point.clone();
        let stored = call(&serde_json::json!({"abi":2,"op":"stored_staff_configuration","state":configuration}).to_string());
        assert_eq!(stored["ok"], true, "{stored}");
        let stored: serde_json::Value = serde_json::from_str(stored["result"].as_str().unwrap()).unwrap();
        assert_eq!(stored, configuration);
        let request = call(&serde_json::json!({"abi":2,"op":"staff_request",
            "configurations":[{"at":{"numerator":0,"denominator":1},"configuration":stored}],
            "reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"A","alter":0,"octave":4},"events":[]},
            "at":{"numerator":0,"denominator":1}}).to_string());
        assert_eq!(request["ok"], true, "{request}");
        let request: serde_json::Value = serde_json::from_str(request["result"].as_str().unwrap()).unwrap();
        assert_eq!(request["configuration"]["tone_diamond"], point);
        assert_eq!(request["initial_tone_diamond"], point);
        let temperament = melo_api::TemperamentData::from_json(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/temperaments/syntonic.temperament.json"
        )))
        .unwrap();
        let sound_state = melo_api::syntonic_realtime_snapshot(
            melo_api::DtTuningDto { period_cents: 1200.0, generator_cents: 696.5, reference_tone_hz: 440.0, tone_diamond_x: 60.0, tone_diamond_y: 40.0 },
            1,
            11,
        )
        .unwrap();
        for (n_per, n_gen) in [(0, 4), (1, -2), (0, 1)] {
            let shown = call(&serde_json::json!({"abi":2,"op":"note_sounding_pitch","state":request,"nPer":n_per,"nGen":n_gen}).to_string());
            assert_eq!(shown["ok"], true, "{shown}");
            let sounded = melo_api::note_frequency(n_per, n_gen, &sound_state, &temperament).unwrap();
            assert_eq!(shown["result"]["frequency_hz"].as_f64().unwrap().to_bits(), sounded.frequency_hz.to_bits());
            // The generator (0, 1) is pulled toward the temperament's
            // just-intonation pitch.
            if (n_per, n_gen) == (0, 1) {
                let regular = 440.0 * 2f64.powf(696.5 / 1200.0);
                assert!((1200.0 * (sounded.frequency_hz / regular).log2()).abs() > 1.0);
            }
        }
    }

    #[test]
    fn state_aware_entry_and_exact_continuation_answer_through_abi_2() {
        let mut moved:serde_json::Value=serde_json::from_str(STATE).unwrap();
        moved["reference_timeline"]["initial"]=serde_json::json!({"step":"G","alter":0,"octave":4});
        let moved=moved.to_string();
        let entry = call(&format!(
            r#"{{"abi":2,"op":"entry_from_standard_pitch","state":{moved},"step":"G","alter":0,"octave":4}}"#
        ));
        assert_eq!(entry["ok"], true, "{entry}");
        assert_eq!(entry["result"]["nPer"], 0);
        assert_eq!(entry["result"]["nGen"], 0);

        let d4_hz = 440.0 * 2f64.powf((62.0 - 69.0) / 12.0);
        let continuation = call(&format!(
            r#"{{"abi":2,"op":"note_continuation","state":{moved},"frequency_hz":{d4_hz}}}"#
        ));
        assert_eq!(continuation["ok"], true, "{continuation}");
        assert_eq!(continuation["result"]["nPer"], -1);
        assert_eq!(continuation["result"]["nGen"], 1);
        let reframed = call(&format!(
            r#"{{"abi":2,"op":"reframe_note","state":{STATE},"target_state":{moved},"nPer":0,"nGen":0}}"#
        ));
        assert_eq!(reframed["ok"], true, "{reframed}");
        assert_eq!(reframed["result"]["nPer"], -1);
        assert_eq!(reframed["result"]["nGen"], 1);
        let missing = call(&with_state("reframe_note", r#", "nPer":0,"nGen":0"#));
        assert_eq!(missing["ok"], false);
    }

    #[test]
    fn vst3_profile_transaction_is_kernel_owned_and_complete() {
        let response = call(&with_state(
            "vst3_profile_transaction",
            r#", "slot":1, "generation":4294967295, "sample_offset":17"#,
        ));
        assert_eq!(response["ok"], true);
        let points = response["result"].as_array().unwrap();
        assert_eq!(points.len(), 26);
        assert_eq!(points.first().unwrap()["param_id"], 0x4A50_0100u32);
        assert_eq!(points.last().unwrap()["param_id"], 0x4A50_0119u32);
        assert!(points.iter().all(|point| point["sample_offset"] == 17));
    }

    #[test]
    fn tonic_pitch_label_names_the_sounding_tonic_through_abi_2() {
        // Owner spec 2026-08-17: "[PitchN]:" left of the tonic indicator.
        let response = call(&with_state("tonic_pitch_label", ""));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["result"]["schema"], "melo.tonic-pitch-label.v1");
        assert_eq!(response["result"]["label"], "C4");
        assert_eq!(response["result"]["key_number"], 60);
    }

    #[test]
    fn periodic_origins_are_relative_to_a_non_do_extent_lower_bound() {
        let soprano = STATE.replace(
            r#""extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}}"#,
            r#""extent":{"lower":{"nPer":3,"nGen":-5},"upper":{"nPer":4,"nGen":-5}}"#,
        );
        let response = call(&format!(
            r#"{{"abi":2,"op":"periodic_origins","state":{soprano}}}"#
        ));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["result"]["do_cents_above_extent_lower"], 900.0);
        assert_eq!(response["result"]["tonic_cents_above_extent_lower"], 900.0);
    }

    #[test]
    fn section_alignment_crosses_the_real_bridge_and_rejects_invalid_coverage() {
        let request = format!(
            r#"{{"abi":2,"op":"align_section_frames","state":{STATE},"preserve_gaps":false,"sections":[{{"state":{STATE},"segments":[{{"lower_cents":0,"upper_cents":1400,"whole":false}}]}}]}}"#
        );
        let result = call(&request);
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["result"]["bands"][0]["upper_cents"], 1400.0);
        assert_eq!(result["result"]["bands"][0]["segments"].as_array().unwrap().len(), 2);
        assert_eq!(call(&request.replace("\"upper_cents\":1400", "\"upper_cents\":-1"))["ok"], false);
        assert_eq!(call(&request.replace("\"preserve_gaps\":false", "\"preserve_gaps\":null"))["ok"], false);
    }

    #[test]
    fn retuning_reorders_crossing_extent_endpoints_without_changing_note_identity() {
        // (-4,7) crosses Re0 at the equal division generator 4800/7.
        // Use (-7,12), whose crossing is700 within the supported range.
        let original = STATE
            .replace(r#""initial_generator_cents":700.0"#, r#""initial_generator_cents":696.0"#)
            .replace(r#""generator_cents": 700.0"#, r#""generator_cents": 696.0"#)
            .replace(
                r#""lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}"#,
                r#""lower": {"nPer": -7, "nGen": 12}, "upper": {"nPer": 0, "nGen": 0}"#,
            );
        let response = call(&format!(
            r#"{{"abi":2,"op":"retune_generator","state":{original},"generator_cents":710.0}}"#
        ));
        assert_eq!(response["ok"], true, "{response}");
        let result = response["result"].as_str().unwrap();
        let result: serde_json::Value = serde_json::from_str(result).unwrap();
        assert_eq!(
            result["configuration"]["extent"]["lower"],
            serde_json::json!({"nPer":0,"nGen":0})
        );
        assert_eq!(
            result["configuration"]["extent"]["upper"],
            serde_json::json!({"nPer":-7,"nGen":12})
        );
        assert_eq!(result["configuration"]["generator_cents"], 710.0);
    }

    #[test]
    fn empty_written_frame_retention_reaches_both_abi_paths() {
        for banded in [false, true] {
            let result = call(&format!(
                r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{{"notes":[]}},"declared_extent":"tonic-bounded","options":{{"retain_written_extent":true,"elide_empty_periods":{banded}}}}}"#
            ));
            assert_eq!(result["ok"], true, "{result}");
            let segments = if banded {
                &result["result"]["bands"][0]["segments"]
            } else {
                &result["result"]["segments"]
            };
            assert_eq!(segments[0]["lower_cents"], 0.0);
            assert_eq!(segments[0]["upper_cents"], 1200.0);
        }
        let malformed = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{{"notes":[]}},"declared_extent":"tonic-bounded","options":{{"retain_written_extent":"yes"}}}}"#
        ));
        assert_eq!(malformed["ok"], false);
    }

    #[test]
    fn unelided_frame_metadata_labels_the_next_tonic_above_a_tonic_free_band() {
        // STATE is a legacy whole-octave default (Do4..Do5) with no notes:
        // centred on the octave's middle and ratio-expanded (owner
        // 2026-09-15, 1a) it spans Re4 to La4 and holds no Do row, so its
        // tonic label names the first Do above the band, C5.
        let response = call(&with_state(
            "frame_bands_for_melody",
            r#", "melody":{"notes":[]}, "declared_extent":"tonic-bounded", "options":{"elide_empty_periods":false}"#,
        ));
        assert_eq!(response["ok"], true, "{response}");
        let band = &response["result"]["bands"][0];
        assert_eq!(response["result"]["bands"].as_array().unwrap().len(), 1);
        assert!(
            (band["lower_cents"].as_f64().unwrap() - 1200.0 * (9.0_f64 / 8.0).log2()).abs() < 1e-9,
            "{band}"
        );
        assert_eq!(band["tonic_label"]["label"], "C5");
        assert_eq!(band["label_period_index"], 1);
    }

    #[test]
    fn frame_for_melody_empty_melody_has_ratio_edges_through_abi_2() {
        // The 2026-09-08 owner correction encloses the centred half-period
        // minimum with ratio-lines through the existing ABI operation; the
        // 2026-09-15 ruling (1a) centres it on the extent's middle, so the
        // legacy Do4..Do5 default spans Re (9/8) to La (5/3), tempered La at
        // 900 cents snapping onto its 884-cent line.
        let response = call(&with_state(
            "frame_for_melody",
            r#","melody":{"notes":[]},"declared_extent":"tonic-bounded""#,
        ));
        assert_eq!(response["ok"], true, "{response}");
        let frame = &response["result"];
        assert_eq!(frame["schema"], "melo.frame.v2");
        assert_eq!(frame["tonic_ambit"], "tonic-bounded");
        let segments = frame["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0]["whole"], false);
        assert!(
            (segments[0]["lower_cents"].as_f64().unwrap() - 1200.0 * (9.0_f64 / 8.0).log2()).abs()
                < 1e-9
        );
        assert!(
            (segments[0]["upper_cents"].as_f64().unwrap() - 1200.0 * (5.0_f64 / 3.0).log2()).abs()
                < 1e-9
        );
        assert_eq!(melo_musescore_bridge_abi_version(), 2);
    }

    #[test]
    fn ratio_extent_option_returns_a_fixed_so_to_do_frame_through_abi_2() {
        let state = STATE.replace(
            r#""extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}}"#,
            r#""extent":{"lower":{"nPer":-2,"nGen":-1},"upper":{"nPer":-1,"nGen":-2}}"#,
        );
        let response = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{state},"melody":{{"notes":[{{"nPer":-2,"nGen":-1}}]}},"declared_extent":"tonic-bounded","options":{{"ratio_extent":{{"lower":{{"period":-1,"ratio":"3/2"}},"upper":{{"period":0,"ratio":"1/1"}}}}}}}}"#
        ));
        assert_eq!(response["ok"], true, "{response}");
        let segments = response["result"]["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0]["whole"], false);
        let lower = segments[0]["lower_cents"].as_f64().unwrap();
        let upper = segments[0]["upper_cents"].as_f64().unwrap();
        assert!((lower - 1.955000865387433).abs() < 1e-9);
        assert!((upper - 500.0).abs() < 1e-9);
        assert!((upper - lower - 498.0449991346125).abs() < 1e-9);
    }

    // Milestone 8: the frame op's OPTIONAL `options` object. Omitted, null,
    // or elide_empty_periods=false -> the unbanded frame through the same
    // serializer (byte-identical raw text); true -> the banded frame; a
    // malformed options object is an error envelope, never a silent
    // downgrade. Same op name, same ABI.
    fn raw(request: &str) -> String {
        let c_request = CString::new(request).unwrap();
        let ptr = melo_musescore_bridge_request(c_request.as_ptr());
        assert!(!ptr.is_null());
        response_text(ptr)
    }

    #[test]
    fn tonic_pitch_label_period_index_is_additive_and_names_that_periods_octave() {
        let today = raw(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE}}}"#
        ));
        let null_index = raw(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE},"period_index":null}}"#
        ));
        assert_eq!(today, null_index);
        let zero = call(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE},"period_index":0}}"#
        ));
        let v: serde_json::Value = serde_json::from_str(&today).unwrap();
        assert_eq!(zero["result"], v["result"]);
        assert_eq!(v["result"]["label"], "C4");
        let low = call(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE},"period_index":-2}}"#
        ));
        assert_eq!(low["result"]["label"], "C2");
        assert_eq!(low["result"]["key_number"], 36);
        let high = call(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE},"period_index":2}}"#
        ));
        assert_eq!(high["result"]["label"], "C6");
        let bad = call(&format!(
            r#"{{"abi":2,"op":"tonic_pitch_label","state":{STATE},"period_index":"two"}}"#
        ));
        assert_eq!(bad["ok"], false);
        assert_eq!(melo_musescore_bridge_abi_version(), 2);
    }

    #[test]
    fn frame_op_options_are_additive_and_the_off_path_is_byte_identical() {
        let melodies = [
            r#"{"notes":[]}"#,
            r#"{"notes":[{"nPer":1,"nGen":-2},{"nPer":1,"nGen":-1},{"nPer":2,"nGen":-2},{"nPer":3,"nGen":-2}]}"#,
            r#"{"notes":[{"nPer":0,"nGen":1},{"nPer":1,"nGen":1},{"nPer":1,"nGen":-1}]}"#,
            r#"{"notes":[{"nPer":-1,"nGen":1},{"nPer":2,"nGen":0}]}"#,
            r#"{"notes":[{"nPer":-2,"nGen":0},{"nPer":-2,"nGen":1},{"nPer":2,"nGen":0},{"nPer":1,"nGen":3}]}"#,
        ];
        for melody in melodies {
            let today = raw(&format!(
                r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded"}}"#
            ));
            let null_options = raw(&format!(
                r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":null}}"#
            ));
            let false_options = raw(&format!(
                r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{"elide_empty_periods":false}}}}"#
            ));
            let empty_options = raw(&format!(
                r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{}}}}"#
            ));
            assert_eq!(today, null_options, "{melody}");
            assert_eq!(today, false_options, "{melody}");
            assert_eq!(today, empty_options, "{melody}");
            let v: serde_json::Value = serde_json::from_str(&today).unwrap();
            assert_eq!(v["ok"], true);
            assert_eq!(v["result"]["schema"], "melo.frame.v2");
        }
        let banded = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{},"declared_extent":"tonic-bounded","options":{{"elide_empty_periods":true}}}}"#,
            melodies[4]
        ));
        assert_eq!(banded["ok"], true, "{banded}");
        assert_eq!(banded["result"]["schema"], "melo.frame-bands.v1");
        assert_eq!(banded["result"]["bands"].as_array().unwrap().len(), 2);
        assert_eq!(banded["result"]["omitted_period_count"], 3);
        assert_eq!(banded["result"]["bands"][0]["tonic_label"]["label"], "C2");
        assert_eq!(banded["result"]["bands"][1]["tonic_label"]["label"], "C6");
        // Malformed options keep the existing error-envelope form.
        let bad = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{{"notes":[]}},"declared_extent":"tonic-bounded","options":{{"elide_empty_periods":"yes"}}}}"#
        ));
        assert_eq!(bad["ok"], false);
        assert!(bad["error"].as_str().unwrap().contains("frame options"));
        let zero = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{{"notes":[]}},"declared_extent":"tonic-bounded","options":{{"elide_empty_periods":true,"min_band_periods":0}}}}"#
        ));
        assert_eq!(zero["ok"], false);
        let not_object = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{{"notes":[]}},"declared_extent":"tonic-bounded","options":7}}"#
        ));
        assert_eq!(not_object["ok"], false);
        assert_eq!(melo_musescore_bridge_abi_version(), 2);
    }

    #[test]
    fn frame_op_extra_cents_extend_the_unbanded_and_banded_frames() {
        // Owner rule 2026-08-19 (7b): options.extra_cents makes the frame cover
        // those cents (like a note would), with the visible edge resolved
        // outward to a fixed ratio-line; empty or absent = today's frame.
        let melody = r#"{"notes":[{"nPer":1,"nGen":-2},{"nPer":2,"nGen":-2}]}"#;
        let plain = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded"}}"#
        ));
        let empty_extra = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{"extra_cents":[]}}}}"#
        ));
        assert_eq!(plain, empty_extra, "empty extra_cents is today's frame");
        let covered = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{"extra_cents":[-300.0]}}}}"#
        ));
        assert_eq!(covered["ok"], true, "{covered}");
        assert_eq!(covered["result"]["schema"], "melo.frame.v2");
        let lowest = covered["result"]["segments"][0]["lower_cents"]
            .as_f64()
            .unwrap();
        assert!(
            (lowest - (1200.0 * (5.0_f64 / 3.0).log2() - 1200.0)).abs() < 1e-6,
            "lower cut at the nearest outward ratio-line: {lowest}"
        );
        let banded = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{"elide_empty_periods":true,"extra_cents":[-300.0]}}}}"#
        ));
        assert_eq!(banded["ok"], true, "{banded}");
        assert_eq!(banded["result"]["schema"], "melo.frame-bands.v1");
        let bottom = banded["result"]["bands"][0]["lower_cents"]
            .as_f64()
            .unwrap();
        assert!(
            bottom <= -300.0 + 1e-6,
            "banded frame covers the extra cents: {bottom}"
        );
        let bad = call(&format!(
            r#"{{"abi":2,"op":"frame_for_melody","state":{STATE},"melody":{melody},"declared_extent":"tonic-bounded","options":{{"extra_cents":"low"}}}}"#
        ));
        assert_eq!(bad["ok"], false, "malformed extra_cents is refused: {bad}");
    }

    fn state_with_generator(generator: f64) -> serde_json::Value {
        let mut state: serde_json::Value = serde_json::from_str(STATE).unwrap();
        state["configuration"]["generator_cents"] = serde_json::json!(generator);
        state["initial_generator_cents"] = serde_json::json!(generator);
        state["reference_timeline"]["events"] = serde_json::json!([{"at":{"numerator":7,"denominator":8},"interval":{"nPer":-1,"nGen":3}}]);
        state["at"] = serde_json::json!({"numerator":7,"denominator":8});
        state
    }

    fn hit(state: &serde_json::Value, role: &str, geometry: serde_json::Value) -> serde_json::Value {
        call(&serde_json::json!({"abi":2,"op":"header_pitch_hit","state":state,"role":role,"period_index":0,"geometry":geometry}).to_string())
    }

    #[test]
    fn pitch_hit_testing_requires_header_ownership_and_finite_visible_ink() {
        for generator in [700.0, 4800.0 / 7.0, 720.0] {
            let state = state_with_generator(generator);
            for scale in [0.5, 1.0, 2.0] {
                let geometry = serde_json::json!({"ink":[-20.0*scale,10.0*scale,15.0*scale,8.0*scale],"point":[-12.0*scale,14.0*scale]});
                let owned = hit(&state, HEADER_PITCH_ROLE, geometry.clone());
                assert_eq!((owned["ok"].clone(), owned["result"].clone()), (true.into(), true.into()), "{owned}");
                let other = hit(&state, "key-change-pitch", geometry);
                assert_eq!((other["ok"].clone(), other["result"].clone()), (true.into(), false.into()), "{other}");
            }
            for geometry in [serde_json::json!({"ink":[0,0,0,8],"point":[0,4]}), serde_json::json!({"ink":[0,0,15,8],"point":[16,4]})] {
                let miss = hit(&state, HEADER_PITCH_ROLE, geometry);
                assert_eq!((miss["ok"].clone(), miss["result"].clone()), (true.into(), false.into()), "{miss}");
            }
        }
    }

    #[test]
    fn the_hit_test_role_is_the_role_the_header_edit_accepts() {
        // The hit test and the edit name the same painted label.
        let state = state_with_generator(700.0);
        let edit = |role: &str| call(&serde_json::json!({"abi":2,"op":"header_pitch_edit","state":state,"role":role,"period_index":0,"pitch":"E4"}).to_string());
        assert_eq!(edit(HEADER_PITCH_ROLE)["ok"], true, "{}", edit(HEADER_PITCH_ROLE));
        assert_eq!(edit("key-change-pitch")["ok"], false);
    }

    #[test]
    fn the_hit_test_counts_every_edge_and_refuses_what_it_cannot_measure() {
        let state = state_with_generator(700.0);
        let ink = serde_json::json!([-20.0, 10.0, 15.0, 8.0]);
        let answer = |point: [f64; 2]| {
            let response = hit(&state, HEADER_PITCH_ROLE, serde_json::json!({"ink": ink, "point": point}));
            assert_eq!(response["ok"], true, "{response}");
            response["result"].as_bool().unwrap()
        };
        assert!(answer([-12.0, 14.0]), "inside");
        for edge in [[-20.0, 14.0], [-5.0, 14.0], [-12.0, 10.0], [-12.0, 18.0], [-20.0, 10.0], [-5.0, 18.0]] {
            assert!(answer(edge), "edge {edge:?}");
        }
        for outside in [[-20.001, 14.0], [-4.999, 14.0], [-12.0, 9.999], [-12.0, 18.001], [100.0, 100.0]] {
            assert!(!answer(outside), "outside {outside:?}");
        }
        let zero_width = hit(&state, HEADER_PITCH_ROLE, serde_json::json!({"ink":[0,0,0,8],"point":[0,4]}));
        assert_eq!(zero_width["result"], false);
        let zero_height = hit(&state, HEADER_PITCH_ROLE, serde_json::json!({"ink":[0,0,15,0],"point":[4,0]}));
        assert_eq!(zero_height["result"], false);
        let overflow = hit(&state, HEADER_PITCH_ROLE, serde_json::json!({"ink":[1e308,0,1e308,8],"point":[0,4]}));
        assert_eq!(overflow["ok"], false);
        assert_eq!(overflow["error"], "The pitch label's measured geometry must be finite.");
        let overflow_other_role = hit(&state, "key-change-pitch", serde_json::json!({"ink":[1e308,0,1e308,8],"point":[0,4]}));
        assert_eq!(overflow_other_role["result"], false, "a role that is not the header's is never a hit, measured or not");
        for malformed in [
            serde_json::json!({"ink":[1,2],"point":[0,0]}),
            serde_json::json!({"ink":[1,2,3,4,5],"point":[0,0]}),
            serde_json::json!({"ink":[1,2,3,4],"point":[0,0,0]}),
            serde_json::json!({"ink":[1,2,3,"4"],"point":[0,0]}),
            serde_json::json!({"ink":[1,2,3,4]}),
            serde_json::json!({"point":[0,0]}),
            serde_json::json!({"ink":[1,2,3,4],"point":[0,0],"extra":1}),
            serde_json::json!([1, 2]),
            serde_json::json!(null),
        ] {
            for role in [HEADER_PITCH_ROLE, "key-change-pitch"] {
                assert_eq!(hit(&state, role, malformed.clone())["ok"], false, "{role} {malformed}");
            }
        }
        let no_label = call(&serde_json::json!({"abi":2,"op":"header_pitch_hit","state":state,"role":HEADER_PITCH_ROLE,"period_index":2147483647,"geometry":{"ink":ink,"point":[-12.0,14.0]}}).to_string());
        assert_eq!(no_label["ok"], false, "{no_label}");
        let no_state = call(r#"{"abi":2,"op":"header_pitch_hit","state":{"nope":1},"role":"staff-header-tonic-pitch","period_index":0,"geometry":{"ink":[0,0,1,1],"point":[0,0]}}"#);
        assert_eq!(no_state["ok"], false);
    }

    fn inherit(source: &serde_json::Value, local: &serde_json::Value) -> serde_json::Value {
        call(&serde_json::json!({"abi":2,"op":"inherit_staff_configuration","state":source,"local":local}).to_string())
    }

    fn stored_configuration() -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(STATE).unwrap()["configuration"].clone()
    }

    #[test]
    fn added_staff_inherits_shared_configuration_but_keeps_its_own_extent() {
        let mut source = stored_configuration();
        let mut local = source.clone();
        local["extent"]["lower"]["nPer"] = serde_json::json!(0);
        local["extent"]["upper"]["nPer"] = serde_json::json!(1);
        source["mode_rotation"] = serde_json::json!(4);
        for generator in [700.0, 4800.0 / 7.0, 720.0] {
            source["generator_cents"] = serde_json::json!(generator);
            let response = inherit(&source, &local);
            assert_eq!(response["ok"], true, "{response}");
            let inherited: serde_json::Value = serde_json::from_str(response["result"].as_str().unwrap()).unwrap();
            let mut expected = source.clone();
            expected["extent"] = local["extent"].clone();
            assert_eq!(inherited, expected);
            assert!(inherited.get("reference").is_none());
            // The reply string is the Kernel's own serialization.
            assert_eq!(response["result"], melo_api::melo_staff_stored_configuration_v3_json(&inherited.to_string()).unwrap());
        }
        local["reference"] = serde_json::json!("none");
        assert_eq!(inherit(&source, &local)["ok"], false);
    }

    #[test]
    fn inheriting_keeps_the_source_when_extents_match_and_refuses_an_invalid_side() {
        let source = stored_configuration();
        let same = inherit(&source, &source);
        assert_eq!(same["ok"], true, "{same}");
        assert_eq!(same["result"], melo_api::melo_staff_stored_configuration_v3_json(&source.to_string()).unwrap());
        let mut local = source.clone();
        local["extent"]["upper"]["nPer"] = serde_json::json!(3);
        let differing = inherit(&source, &local);
        assert_eq!(differing["ok"], true, "{differing}");
        let inherited: serde_json::Value = serde_json::from_str(differing["result"].as_str().unwrap()).unwrap();
        assert_eq!(inherited["extent"], local["extent"]);
        assert_eq!(inherited["generator_cents"], source["generator_cents"]);
        let mut invalid = source.clone();
        invalid["scale"] = serde_json::json!(["M2", "m2"]);
        assert_eq!(inherit(&invalid, &source)["ok"], false, "invalid source");
        assert_eq!(inherit(&source, &invalid)["ok"], false, "invalid local");
        assert_eq!(inherit(&source, &serde_json::Value::Null)["ok"], false, "missing local");
        assert_eq!(inherit(&serde_json::Value::Null, &source)["ok"], false, "missing source");
    }
}
