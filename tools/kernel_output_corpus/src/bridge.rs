// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `bridge` section: every operation of the MeloPresto Score bridge.

use crate::report::{result_value, Report};
use serde_json::{json, Value};
use std::path::Path;

/// Every operation the bridge dispatches.
pub const OPERATIONS: [&str; 55] = [
    "chord_evidence_validate",
    "chord_bass_suffix_validate",
    "validate",
    "staff_metrics",
    "generator_range",
    "tone_diamond_settings",
    "change_indicator",
    "connector_glyph",
    "note_label_pack_ids",
    "note_label_pack_display_name",
    "scale_dot_labels",
    "scale_dots",
    "nearest_pitch",
    "step_pitch",
    "state_change_options",
    "header_pitch_edit",
    "header_pitch_hit",
    "relative_key_edit",
    "relative_key_editor",
    "default_reference_timeline",
    "default_staff_configuration",
    "staff_request",
    "staff_request_at",
    "staff_configuration",
    "inherit_staff_configuration",
    "validate_staff_context",
    "stored_staff_configuration",
    "musicxml_reference_v5_xml",
    "musicxml_configuration_v5_xml",
    "musicxml_reference_v5_json",
    "musicxml_configuration_v5_json",
    "apply_state_change",
    "frame_bands_for_melody",
    "frame_for_melody",
    "align_section_frames",
    "ji_lines",
    "tonic_cents_above_do",
    "periodic_origins",
    "tonic_pitch_label",
    "note_cents_above_extent_lower",
    "widen_extent",
    "fit_extent",
    "retune_generator",
    "default_instrument_extent",
    "default_vocal_extent",
    "note_sounding_pitch",
    "vst3_profile_transaction",
    "notehead_class",
    "songwide_tonic_ambit",
    "tonic_ambit",
    "entry_from_standard_pitch",
    "reframe_note",
    "note_continuation",
    "transpose_note",
    "same_reference",
];

/// Operations the bridge once offered and MeloPresto Score never sent. The
/// bridge must refuse each of them (`KERN-006`); their cases stay in the
/// corpus so that a run shows the refusal.
pub const NEVER_SENT: [&str; 5] = [
    "staff_lines",
    "extent_boundaries",
    "note_placement",
    "fallback_pitch",
    "musicxml_enrich_v5",
];

/// The small MusicXML score the enrichment cases use.
pub const ENRICHMENT_SOURCE: &str = "<?xml version=\"1.0\"?>\n<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Voice</part-name></score-part></part-list>\n<part id=\"P1\"><measure number=\"1\"><attributes><divisions>7</divisions></attributes>\n<note><pitch><step>C</step><octave>4</octave></pitch><duration>7</duration></note>\n<note><pitch><step>D</step><octave>4</octave></pitch><duration>7</duration></note></measure>\n<measure number=\"2\"><attributes><divisions>3</divisions></attributes>\n<note><pitch><step>E</step><octave>4</octave></pitch><duration>3</duration></note>\n<note><pitch><step>F</step><octave>4</octave></pitch><duration>3</duration></note></measure></part></score-partwise>";

/// Operations that did not get at least one success and one refusal.
pub fn coverage_gaps(r: &Report) -> Vec<String> {
    OPERATIONS
        .iter()
        .filter_map(|name| {
            let (ok, refused) = r.bridge_counts.get(*name).copied().unwrap_or((0, 0));
            (ok == 0 || refused == 0).then(|| format!("{name}: {ok} successes, {refused} refusals"))
        })
        .chain(NEVER_SENT.iter().filter_map(|name| {
            let (ok, refused) = r.bridge_counts.get(*name).copied().unwrap_or((0, 0));
            (ok != 0 || refused == 0)
                .then(|| format!("{name}: the bridge must refuse it; {ok} successes, {refused} refusals"))
        }))
        .collect()
}

fn at(numerator: i64, denominator: i64) -> Value {
    json!({"numerator": numerator, "denominator": denominator})
}

fn note(n_per: i64, n_gen: i64) -> Value {
    json!({"nPer": n_per, "nGen": n_gen})
}

/// The operations whose replies carry note labels, written in the request's
/// `pack_id`.
const LABELLED: [&str; 4] = ["scale_dot_labels", "state_change_options", "change_indicator", "relative_key_editor"];

/// A request with the ABI field and the operation name. A labelled operation
/// names the canonical pack unless the fields name one.
fn op(name: &str, fields: Value) -> Value {
    let mut request = json!({"abi": 2, "op": name});
    if name == "scale_dot_labels" {
        request["lower_cents"] = json!(0.0);
        request["upper_cents"] = json!(1200.0);
    }
    if LABELLED.contains(&name) {
        request["pack_id"] = json!("melo-canonical-solfa");
    }
    for (key, value) in fields.as_object().expect("fields are an object") {
        request[key] = value.clone();
    }
    request
}

/// Insert the namespace declaration the XML readers need after the first
/// element name of a fragment the writers produced.
fn wrap_fragment(xml: &str) -> String {
    let end = xml.find([' ', '>', '/']).expect("fragment has an element");
    format!(
        "{} xmlns:melo=\"urn:melopresto:musicxml:5\"{}",
        &xml[..end],
        &xml[end..]
    )
}

/// Every string stored under an `id` key anywhere in a value, in order.
fn collect_ids(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if key == "id" {
                    if let Some(text) = inner.as_str() {
                        found.push(text.to_string());
                    }
                }
                collect_ids(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_ids(item, found)),
        _ => {}
    }
}

/// The staff states every state-taking operation is exercised over.
pub struct States {
    /// 700 cents, plain.
    pub plain: Value,
    /// 696.578 cents, La mode, wider extent.
    pub mode: Value,
    /// 702 cents, a key change at 7/8 in the reference timeline, queried
    /// at 7/8.
    pub keyed: Value,
    /// 720 cents, major pentatonic collection, Do mode.
    pub pentatonic: Value,
    /// The keyed state's earlier self, at time zero.
    pub keyed_before: Value,
}

impl States {
    fn all(&self) -> [(&'static str, &Value); 4] {
        [
            ("plain700", &self.plain),
            ("mode696", &self.mode),
            ("keyed702", &self.keyed),
            ("pent720", &self.pentatonic),
        ]
    }
}

pub fn build_states(r: &mut Report) -> States {
    let timeline0 = result_value(&r.bridge(
        "derive_timeline",
        &op("default_reference_timeline", json!({})),
        Some(true),
    ));
    let config0 = result_value(&r.bridge(
        "derive_configuration",
        &op("default_staff_configuration", json!({})),
        Some(true),
    ));
    let plain = result_value(&r.bridge(
        "derive_plain",
        &op(
            "staff_request",
            json!({"configurations": [{"at": at(0, 1), "configuration": config0}],
                   "reference_timeline": timeline0, "at": at(0, 1)}),
        ),
        Some(true),
    ));
    // Mode state: retune, rotate the mode, widen the extent.
    let retuned = result_value(&r.bridge(
        "derive_696",
        &op(
            "retune_generator",
            json!({"state": plain, "generator_cents": 696.578}),
        ),
        Some(true),
    ));
    let rotated = result_value(&r.bridge(
        "derive_mode",
        &op(
            "apply_state_change",
            json!({"state": retuned, "choice": "mode:1"}),
        ),
        Some(true),
    ));
    let mode = result_value(&r.bridge(
        "derive_wide",
        &op(
            "widen_extent",
            json!({"state": rotated, "nPer": 3, "nGen": -2}),
        ),
        Some(true),
    ));
    // Keyed state: 702 cents and a key change at 7/8.
    let at702 = result_value(&r.bridge(
        "derive_702",
        &op(
            "retune_generator",
            json!({"state": plain, "generator_cents": 702.0}),
        ),
        Some(true),
    ));
    let keyed_timeline = result_value(&r.bridge(
        "derive_key_change",
        &op(
            "relative_key_edit",
            json!({"state": at702, "at": at(7, 8), "interval": note(-1, 3)}),
        ),
        Some(true),
    ));
    let keyed_config = at702["configuration"].clone();
    let keyed = result_value(&r.bridge(
        "derive_keyed",
        &op(
            "staff_request",
            json!({"configurations": [{"at": at(0, 1), "configuration": keyed_config}],
                   "reference_timeline": keyed_timeline, "at": at(7, 8)}),
        ),
        Some(true),
    ));
    let keyed_before = result_value(&r.bridge(
        "derive_keyed_before",
        &op(
            "staff_request",
            json!({"configurations": [{"at": at(0, 1), "configuration": keyed["configuration"]}],
                   "reference_timeline": keyed["reference_timeline"], "at": at(0, 1)}),
        ),
        Some(true),
    ));
    // Pentatonic state.
    let at720 = result_value(&r.bridge(
        "derive_720",
        &op(
            "retune_generator",
            json!({"state": plain, "generator_cents": 720.0}),
        ),
        Some(true),
    ));
    let pentatonic = result_value(&r.bridge(
        "derive_pentatonic",
        &op(
            "apply_state_change",
            json!({"state": at720, "choice": "scale:cycle:major-pentatonic"}),
        ),
        None,
    ));
    States {
        plain,
        mode,
        keyed,
        pentatonic,
        keyed_before,
    }
}

/// Operations that take only a state: every state, then a refusal.
fn state_only(r: &mut Report, states: &States, name: &str) {
    for (label, state) in states.all() {
        r.bridge(label, &op(name, json!({"state": state})), Some(true));
    }
    r.bridge("no_state", &op(name, json!({})), Some(false));
    r.bridge(
        "bad_state",
        &op(name, json!({"state": {"scale": []}})),
        Some(false),
    );
}

/// Operations that take no input: two successes and an ABI refusal.
fn no_input(r: &mut Report, name: &str) {
    r.bridge("first", &op(name, json!({})), Some(true));
    r.bridge(
        "with_extra_field",
        &op(name, json!({"unused": 1})),
        Some(true),
    );
    r.bridge("wrong_abi", &json!({"abi": 3, "op": name}), Some(false));
}

fn lattice_cases(r: &mut Report, states: &States, name: &str, pairs: &[(i64, i64)]) {
    for (label, state) in states.all() {
        for (n_per, n_gen) in pairs {
            r.bridge(
                &format!("{label}.{n_per}_{n_gen}"),
                &op(name, json!({"state": state, "nPer": n_per, "nGen": n_gen})),
                None,
            );
        }
    }
    r.bridge(
        "no_lattice_fields",
        &op(name, json!({"state": states.plain})),
        Some(false),
    );
    r.bridge(
        "no_state",
        &op(name, json!({"nPer": 1, "nGen": -2})),
        Some(false),
    );
}

pub fn run(r: &mut Report, root: &Path) {
    // Envelope-level refusals, outside any one operation.
    r.bridge_text("envelope.malformed_json", "{not json", Some(false));
    r.bridge_text("envelope.no_abi", r#"{"op":"validate"}"#, Some(false));
    r.bridge_text(
        "envelope.wrong_abi",
        r#"{"abi":1,"op":"validate","state":{}}"#,
        Some(false),
    );
    r.bridge_text("envelope.no_op", r#"{"abi":2}"#, Some(false));
    r.bridge_text(
        "envelope.unknown_op",
        r#"{"abi":2,"op":"no_such_operation"}"#,
        Some(false),
    );
    r.bridge_text(
        "envelope.retired_enrich_v4",
        r#"{"abi":2,"op":"musicxml_enrich_v4","musicxml":"<a/>","timeline":{}}"#,
        Some(false),
    );

    let states = build_states(r);
    let pairs: [(i64, i64); 8] = [
        (1, -2),
        (1, -1),
        (1, 0),
        (2, -2),
        (0, 0),
        (1, 5),
        (1, -7),
        (-1, 3),
    ];

    // Whole-state facts.
    for name in [
        "validate",
        "staff_metrics",
        "scale_dot_labels",
        "scale_dots",
        "ji_lines",
        "tonic_cents_above_do",
        "periodic_origins",
        "staff_lines",
        "extent_boundaries",
        "state_change_options",
        "staff_configuration",
    ] {
        state_only(r, &states, name);
    }

    // A pack's display name, for known packs, an unknown pack and no pack.
    for pack in ["melo-canonical-solfa", "slendro", "jale-german", "no-such-pack"] {
        r.bridge(&format!("note_label_pack_display_name.{pack}"), &op("note_label_pack_display_name", json!({"pack_id": pack})), Some(pack != "no-such-pack"));
    }
    r.bridge("note_label_pack_display_name.no_pack_id", &op("note_label_pack_display_name", json!({})), Some(false));

    // The labelled operations in another pack, and with an unknown pack.
    for pack in ["slendro", "jale-german", "no-such-pack"] {
        r.bridge(&format!("scale_dot_labels.{pack}"), &op("scale_dot_labels", json!({"state": states.plain, "pack_id": pack})), Some(pack != "no-such-pack"));
        r.bridge(&format!("state_change_options.{pack}"), &op("state_change_options", json!({"state": states.plain, "pack_id": pack})), Some(pack != "no-such-pack"));
    }

    // MeloPresto Score may send a stored configuration as the state of
    // `staff_configuration`.
    for (label, state) in states.all() {
        r.bridge(
            &format!("{label}.configuration"),
            &op("staff_configuration", json!({"state": state["configuration"]})),
            None,
        );
    }
    let mut bad_configuration = states.plain["configuration"].clone();
    bad_configuration["generator_cents"] = json!("seven hundred");
    r.bridge(
        "bad_configuration",
        &op("staff_configuration", json!({"state": bad_configuration})),
        None,
    );

    // The stored configuration reads a configuration, not a request.
    for (label, state) in states.all() {
        r.bridge(
            label,
            &op(
                "stored_staff_configuration",
                json!({"state": state["configuration"]}),
            ),
            Some(true),
        );
    }
    r.bridge(
        "whole_request",
        &op("stored_staff_configuration", json!({"state": states.plain})),
        Some(false),
    );
    r.bridge(
        "no_state",
        &op("stored_staff_configuration", json!({})),
        Some(false),
    );
    let mut absolute = states.plain["configuration"].clone();
    absolute["reference"] = json!({"frequency-hz": {"hertz": 440.0}});
    r.bridge(
        "absolute_reference",
        &op("stored_staff_configuration", json!({"state": absolute})),
        Some(false),
    );

    // Operations with no input.
    for name in [
        "generator_range",
        "tone_diamond_settings",
        "connector_glyph",
        "note_label_pack_ids",
        "default_reference_timeline",
        "default_staff_configuration",
    ] {
        no_input(r, name);
    }

    // Tonic pitch label with and without a period index.
    for (label, state) in states.all() {
        r.bridge(
            label,
            &op("tonic_pitch_label", json!({"state": state})),
            Some(true),
        );
        for period in [-2, 0, 2] {
            r.bridge(
                &format!("{label}.period{period}"),
                &op(
                    "tonic_pitch_label",
                    json!({"state": state, "period_index": period}),
                ),
                Some(true),
            );
        }
    }
    r.bridge(
        "period_not_integer",
        &op(
            "tonic_pitch_label",
            json!({"state": states.plain, "period_index": "two"}),
        ),
        Some(false),
    );

    // Lattice-note operations.
    lattice_cases(r, &states, "note_placement", &pairs);
    lattice_cases(r, &states, "note_cents_above_extent_lower", &pairs);
    lattice_cases(r, &states, "fallback_pitch", &pairs);
    lattice_cases(r, &states, "note_sounding_pitch", &pairs);
    r.bridge(
        "far_note",
        &op(
            "note_sounding_pitch",
            json!({"state": states.plain, "nPer": 6, "nGen": 0}),
        ),
        Some(false),
    );
    // Sounding pitches just inside and outside the MIDI keys 0 to 127, by
    // every operation that answers with a sounding pitch.
    for (label, n_per, n_gen) in [
        ("key_0", -4, -2),
        ("key_minus_1", -7, 3),
        ("key_minus_10", -6, 0),
        ("key_127", 6, -1),
        ("key_128", 2, 6),
        ("key_129", 5, 1),
    ] {
        r.bridge(&format!("midi_range.{label}"), &op("note_sounding_pitch", json!({"state": states.plain, "nPer": n_per, "nGen": n_gen})), None);
        r.bridge(
            &format!("midi_range.{label}.up_a_step"),
            &op("transpose_note", json!({"state": states.plain, "nPer": n_per, "nGen": n_gen, "steps": 1, "keys": 0})),
            None,
        );
        r.bridge(
            &format!("midi_range.{label}.reframed"),
            &op("reframe_note", json!({"state": states.plain, "target_state": states.keyed, "nPer": n_per, "nGen": n_gen})),
            None,
        );
    }
    for (label, n_per, n_gen, steps, keys) in [("into_below_0", -4, -2, 0, -1), ("into_above_127", 6, -1, 0, 1)] {
        r.bridge(
            &format!("midi_range.{label}"),
            &op("transpose_note", json!({"state": states.plain, "nPer": n_per, "nGen": n_gen, "steps": steps, "keys": keys})),
            None,
        );
    }
    for (label, step, octave) in [("C_minus_1", "C", -1), ("B_minus_2", "B", -2), ("G9", "G", 9), ("A9", "A", 9)] {
        r.bridge(
            &format!("midi_range.entry.{label}"),
            &op("entry_from_standard_pitch", json!({"state": states.plain, "step": step, "alter": 0, "octave": octave})),
            None,
        );
    }
    // Re0 six periods down and up: MIDI keys -10 and 134.
    for (label, frequency_hz) in [("low", 293.6647679174076 / 64.0), ("high", 293.6647679174076 * 64.0)] {
        r.bridge(
            &format!("midi_range.continuation.{label}"),
            &op("note_continuation", json!({"state": states.plain, "frequency_hz": frequency_hz})),
            None,
        );
    }
    lattice_cases(
        r,
        &states,
        "widen_extent",
        &[(3, -2), (0, 0), (-1, 4), (1, -2)],
    );

    // Note-head class over the whole note-class range.
    for n_gen in -17..=17 {
        r.bridge(
            &format!("nGen{n_gen}"),
            &op("notehead_class", json!({"nGen": n_gen})),
            Some(true),
        );
    }
    r.bridge(
        "nGen18",
        &op("notehead_class", json!({"nGen": 18})),
        Some(false),
    );
    r.bridge("no_nGen", &op("notehead_class", json!({})), Some(false));

    // Transposition of a note.
    for (label, state) in states.all() {
        for (n_per, n_gen) in [(1, -2), (1, 1), (2, -3)] {
            for (steps, keys) in [(1, 0), (-1, 0), (0, 1), (0, -1), (3, 0), (0, 12)] {
                r.bridge(
                    &format!("{label}.{n_per}_{n_gen}.steps{steps}_keys{keys}"),
                    &op("transpose_note", json!({"state": state, "nPer": n_per, "nGen": n_gen, "steps": steps, "keys": keys})),
                    None,
                );
            }
        }
    }
    r.bridge(
        "no_steps",
        &op(
            "transpose_note",
            json!({"state": states.plain, "nPer": 1, "nGen": -2}),
        ),
        Some(false),
    );

    // Nearest pitch to a target.
    for (label, state) in states.all() {
        for target in [0.0, 100.0, 350.0, 800.0, 1150.0, -50.0] {
            r.bridge(
                &format!("{label}.target{target}"),
                &op("nearest_pitch", json!({"state": state, "target_cents": target, "current": note(1, -2), "notehead_class": "conventional"})),
                None,
            );
        }
    }
    for class in ["triangle-vertex-up", "triangle-vertex-down"] {
        r.bridge(class, &op("nearest_pitch", json!({"state": states.plain, "target_cents": 800, "current": note(1, -2), "notehead_class": class})), None);
    }
    r.bridge(
        "automatic_class",
        &op(
            "nearest_pitch",
            json!({"state": states.plain, "target_cents": 800, "current": note(1, -2)}),
        ),
        None,
    );
    r.bridge("bad_class", &op("nearest_pitch", json!({"state": states.plain, "target_cents": 800, "current": note(1, -2), "notehead_class": "star"})), Some(false));
    r.bridge(
        "no_target",
        &op(
            "nearest_pitch",
            json!({"state": states.plain, "current": note(1, -2)}),
        ),
        Some(false),
    );

    // Keyboard stepping in all three domains.
    for (label, state) in states.all() {
        for domain in ["lattice", "collection", "period"] {
            for up in [true, false] {
                for (n_per, n_gen) in [(1, -2), (1, 3), (2, -3)] {
                    r.bridge(
                        &format!("{label}.{domain}.up{up}.{n_per}_{n_gen}"),
                        &op("step_pitch", json!({"state": state, "current": note(n_per, n_gen), "up": up, "domain": domain})),
                        None,
                    );
                }
            }
        }
    }
    r.bridge(
        "bad_domain",
        &op(
            "step_pitch",
            json!({"state": states.plain, "current": note(1, -2), "up": true, "domain": "midi"}),
        ),
        Some(false),
    );
    r.bridge(
        "no_direction",
        &op(
            "step_pitch",
            json!({"state": states.plain, "current": note(1, -2), "domain": "lattice"}),
        ),
        Some(false),
    );

    // Entry from a standard pitch name.
    for (label, state) in states.all() {
        for step in ["C", "D", "E", "F", "G", "A", "B"] {
            for (alter, octave) in [(0, 4), (-1, 3), (1, 5)] {
                r.bridge(
                    &format!("{label}.{step}{alter}_{octave}"),
                    &op(
                        "entry_from_standard_pitch",
                        json!({"state": state, "step": step, "alter": alter, "octave": octave}),
                    ),
                    None,
                );
            }
        }
    }
    r.bridge(
        "no_step",
        &op(
            "entry_from_standard_pitch",
            json!({"state": states.plain, "alter": 0, "octave": 4}),
        ),
        Some(false),
    );
    r.bridge(
        "far_octave",
        &op(
            "entry_from_standard_pitch",
            json!({"state": states.plain, "step": "C", "alter": 0, "octave": 40}),
        ),
        Some(false),
    );

    // Continuation from a frequency.
    for (label, state) in states.all() {
        for hertz in [261.6255653005986, 293.6647679174076, 440.0, 100.0, 1000.0] {
            r.bridge(
                &format!("{label}.{hertz}hz"),
                &op(
                    "note_continuation",
                    json!({"state": state, "frequency_hz": hertz}),
                ),
                None,
            );
        }
    }
    r.bridge(
        "no_frequency",
        &op("note_continuation", json!({"state": states.plain})),
        Some(false),
    );

    // Reframing a note between two states.
    let reframe_targets = [
        ("plain_to_keyed", &states.plain, &states.keyed),
        ("keyed_to_plain", &states.keyed, &states.plain),
        ("mode_to_pent", &states.mode, &states.pentatonic),
        ("plain_to_plain", &states.plain, &states.plain),
    ];
    for (label, from, to) in reframe_targets {
        for (n_per, n_gen) in [(0, 0), (1, -2), (1, 1)] {
            r.bridge(
                &format!("{label}.{n_per}_{n_gen}"),
                &op(
                    "reframe_note",
                    json!({"state": from, "target_state": to, "nPer": n_per, "nGen": n_gen}),
                ),
                Some(true),
            );
        }
    }
    r.bridge(
        "no_target_state",
        &op(
            "reframe_note",
            json!({"state": states.plain, "nPer": 0, "nGen": 0}),
        ),
        Some(false),
    );

    // Retuning.
    for (label, state) in states.all() {
        for generator in [685.8, 696.578, 700.0, 702.0, 710.0, 720.0] {
            r.bridge(
                &format!("{label}.to{generator}"),
                &op(
                    "retune_generator",
                    json!({"state": state, "generator_cents": generator}),
                ),
                Some(true),
            );
        }
    }
    r.bridge(
        "far_outside_diatonic_range",
        &op(
            "retune_generator",
            json!({"state": states.plain, "generator_cents": 900.0}),
        ),
        None,
    );
    r.bridge(
        "generator_not_a_number",
        &op(
            "retune_generator",
            json!({"state": states.plain, "generator_cents": "fast"}),
        ),
        Some(false),
    );
    r.bridge(
        "no_generator",
        &op("retune_generator", json!({"state": states.plain})),
        Some(false),
    );

    // Extents.
    for (label, state) in states.all() {
        r.bridge(
            &format!("{label}.fit_melody"),
            &op(
                "fit_extent",
                json!({"state": state, "melody": {"notes": [note(0, 3), note(2, -4), note(1, 0)]}}),
            ),
            Some(true),
        );
        r.bridge(
            &format!("{label}.fit_empty"),
            &op(
                "fit_extent",
                json!({"state": state, "melody": {"notes": []}}),
            ),
            Some(true),
        );
        r.bridge(
            &format!("{label}.default_instrument"),
            &op(
                "default_instrument_extent",
                json!({"state": state, "low_key": 48, "high_key": 84}),
            ),
            Some(true),
        );
        r.bridge(
            &format!("{label}.default_instrument_narrow"),
            &op(
                "default_instrument_extent",
                json!({"state": state, "low_key": 60, "high_key": 72}),
            ),
            None,
        );
        for role in ["soprano", "alto", "tenor", "bass"] {
            r.bridge(
                &format!("{label}.{role}"),
                &op(
                    "default_vocal_extent",
                    json!({"state": state, "low_key": 55, "high_key": 79, "role": role}),
                ),
                None,
            );
        }
    }
    r.bridge(
        "fit_no_melody",
        &op("fit_extent", json!({"state": states.plain})),
        Some(false),
    );
    r.bridge(
        "instrument_inverted_range",
        &op(
            "default_instrument_extent",
            json!({"state": states.plain, "low_key": 90, "high_key": 20}),
        ),
        None,
    );
    r.bridge(
        "instrument_no_keys",
        &op("default_instrument_extent", json!({"state": states.plain})),
        Some(false),
    );
    // MeloPresto Score's "no range" (the whole MIDI key range) and ranges
    // with a key outside the MIDI keys.
    for (label, low_key, high_key) in [
        ("whole_midi_range", 0, 127),
        ("low_below_0", -1, 60),
        ("high_above_127", 60, 128),
        ("both_outside", -5, 200),
        ("inverted_and_outside", 130, 20),
        ("zero_to_126", 0, 126),
    ] {
        r.bridge(
            &format!("instrument_range.{label}"),
            &op("default_instrument_extent", json!({"state": states.plain, "low_key": low_key, "high_key": high_key})),
            None,
        );
        r.bridge(
            &format!("vocal_range.{label}"),
            &op("default_vocal_extent", json!({"state": states.plain, "low_key": low_key, "high_key": high_key, "role": "tenor"})),
            None,
        );
    }
    r.bridge(
        "instrument_range.bad_state_and_outside",
        &op("default_instrument_extent", json!({"state": {"schema": "nothing"}, "low_key": -1, "high_key": 60})),
        None,
    );
    r.bridge(
        "vocal_unknown_role",
        &op(
            "default_vocal_extent",
            json!({"state": states.plain, "low_key": 55, "high_key": 79, "role": "kazoo"}),
        ),
        Some(false),
    );
    r.bridge(
        "vocal_no_role",
        &op(
            "default_vocal_extent",
            json!({"state": states.plain, "low_key": 55, "high_key": 79}),
        ),
        Some(false),
    );

    // State-change options, then every option applied.
    for (label, state) in [
        ("plain700", &states.plain),
        ("mode696", &states.mode),
        ("keyed702", &states.keyed),
        ("pent720", &states.pentatonic),
    ] {
        let options = r.bridge(
            &format!("{label}.list"),
            &op("state_change_options", json!({"state": state})),
            Some(true),
        );
        let mut ids = Vec::new();
        collect_ids(&options["result"], &mut ids);
        for id in ids {
            r.bridge(
                &format!("{label}.{id}"),
                &op("apply_state_change", json!({"state": state, "choice": id})),
                None,
            );
        }
    }
    r.bridge(
        "key_without_reference",
        &op(
            "apply_state_change",
            json!({"state": states.plain, "choice": "key:0:1"}),
        ),
        Some(false),
    );
    r.bridge(
        "unknown_choice",
        &op(
            "apply_state_change",
            json!({"state": states.plain, "choice": "nonsense"}),
        ),
        Some(false),
    );
    r.bridge(
        "no_choice",
        &op("apply_state_change", json!({"state": states.plain})),
        Some(false),
    );

    // Change indicator between two states.
    let mut la_mode = states.keyed.clone();
    la_mode["configuration"]["mode_rotation"] = json!(5);
    let mut retuned_after = states.keyed.clone();
    retuned_after["configuration"]["generator_cents"] = json!(696.578);
    retuned_after["tunings"] =
        json!([{"at": at(7, 8), "generator_cents": 696.578, "period_cents": 1200.0}]);
    r.bridge(
        "key_change",
        &op(
            "change_indicator",
            json!({"old_state": states.keyed_before, "new_state": states.keyed}),
        ),
        Some(true),
    );
    r.bridge(
        "mode_change_after_key",
        &op(
            "change_indicator",
            json!({"old_state": states.keyed, "new_state": la_mode}),
        ),
        None,
    );
    r.bridge(
        "key_and_mode",
        &op(
            "change_indicator",
            json!({"old_state": states.keyed_before, "new_state": la_mode}),
        ),
        None,
    );
    r.bridge(
        "no_change",
        &op(
            "change_indicator",
            json!({"old_state": states.keyed, "new_state": states.keyed}),
        ),
        Some(true),
    );
    r.bridge(
        "tuning_change",
        &op(
            "change_indicator",
            json!({"old_state": states.keyed, "new_state": retuned_after}),
        ),
        None,
    );
    r.bridge(
        "malformed",
        &op(
            "change_indicator",
            json!({"old_state": {"nope": 1}, "new_state": {"nope": 2}}),
        ),
        Some(false),
    );
    r.bridge(
        "no_new_state",
        &op("change_indicator", json!({"old_state": states.keyed})),
        Some(false),
    );

    // Header pitch edit and hit test.
    for (label, state) in states.all() {
        for pitch in ["Db4", "A4", "A#4", "C5", "Bb3"] {
            r.bridge(&format!("{label}.{pitch}"), &op("header_pitch_edit", json!({"state": state, "role": "staff-header-tonic-pitch", "period_index": 0, "pitch": pitch})), Some(true));
        }
    }
    r.bridge("key_change_role", &op("header_pitch_edit", json!({"state": states.keyed, "role": "key-change-pitch", "period_index": 0, "pitch": "Db4"})), None);
    r.bridge("numeric_pitch", &op("header_pitch_edit", json!({"state": states.plain, "role": "staff-header-tonic-pitch", "period_index": 0, "pitch": "64"})), Some(false));
    r.bridge(
        "bad_role",
        &op(
            "header_pitch_edit",
            json!({"state": states.plain, "role": "text", "period_index": 0, "pitch": "C5"}),
        ),
        Some(false),
    );
    r.bridge(
        "no_pitch",
        &op(
            "header_pitch_edit",
            json!({"state": states.plain, "role": "staff-header-tonic-pitch", "period_index": 0}),
        ),
        Some(false),
    );

    let ink = json!([-20.0, 10.0, 15.0, 8.0]);
    let points: [(&str, [f64; 2]); 9] = [
        ("inside", [-12.0, 14.0]),
        ("left_edge", [-20.0, 14.0]),
        ("right_edge", [-5.0, 14.0]),
        ("top_edge", [-12.0, 10.0]),
        ("bottom_edge", [-12.0, 18.0]),
        ("corner", [-20.0, 10.0]),
        ("just_outside_right", [-4.999, 14.0]),
        ("far_outside", [100.0, 100.0]),
        ("origin", [0.0, 0.0]),
    ];
    for (label, state) in [("plain700", &states.plain), ("pent720", &states.pentatonic)] {
        for (name, point) in points {
            r.bridge(
                &format!("{label}.{name}"),
                &op("header_pitch_hit", json!({"state": state, "role": "staff-header-tonic-pitch", "period_index": 0, "geometry": {"ink": ink, "point": point}})),
                Some(true),
            );
        }
        r.bridge(&format!("{label}.degenerate_width"), &op("header_pitch_hit", json!({"state": state, "role": "staff-header-tonic-pitch", "period_index": 0, "geometry": {"ink": [0, 0, 0, 8], "point": [0, 4]}})), Some(true));
        r.bridge(&format!("{label}.degenerate_height"), &op("header_pitch_hit", json!({"state": state, "role": "staff-header-tonic-pitch", "period_index": 0, "geometry": {"ink": [0, 0, 15, 0], "point": [4, 0]}})), None);
        for role in ["key-change-pitch", "text", "staff-header"] {
            r.bridge(&format!("{label}.role_{role}"), &op("header_pitch_hit", json!({"state": state, "role": role, "period_index": 0, "geometry": {"ink": ink, "point": [-12.0, 14.0]}})), None);
        }
    }
    r.bridge("scaled_inside", &op("header_pitch_hit", json!({"state": states.keyed, "role": "staff-header-tonic-pitch", "period_index": 0, "geometry": {"ink": [-40.0, 20.0, 30.0, 16.0], "point": [-24.0, 28.0]}})), Some(true));
    r.bridge("bad_geometry", &op("header_pitch_hit", json!({"state": states.plain, "role": "staff-header-tonic-pitch", "period_index": 0, "geometry": {"ink": [1, 2], "point": [0, 0]}})), Some(false));
    r.bridge("no_role", &op("header_pitch_hit", json!({"state": states.plain, "period_index": 0, "geometry": {"ink": ink, "point": [-12.0, 14.0]}})), Some(false));

    // Relative key edit and editor.
    for (label, state) in states.all() {
        for (when, interval) in [
            ((7, 8), note(-1, 3)),
            ((15, 16), note(2, -1)),
            ((7, 8), note(0, 0)),
            ((3, 4), note(-4, 7)),
            ((3, 4), note(-3, 5)),
        ] {
            r.bridge(
                &format!(
                    "{label}.at{}_{}.{}_{}",
                    when.0, when.1, interval["nPer"], interval["nGen"]
                ),
                &op(
                    "relative_key_edit",
                    json!({"state": state, "at": at(when.0, when.1), "interval": interval}),
                ),
                None,
            );
        }
    }
    r.bridge("interval_with_pitch", &op("relative_key_edit", json!({"state": states.plain, "at": at(7, 8), "interval": {"nPer": 0, "nGen": 1, "pitch": "E4"}})), Some(false));
    r.bridge(
        "pitch_only",
        &op(
            "relative_key_edit",
            json!({"state": states.plain, "at": at(7, 8), "interval": {"pitch": "D4"}}),
        ),
        Some(false),
    );
    r.bridge(
        "at_time_zero",
        &op(
            "relative_key_edit",
            json!({"state": states.plain, "at": at(0, 1), "interval": note(0, 1)}),
        ),
        Some(false),
    );

    let editor_at = at(7, 8);
    for (label, expression) in [
        ("existing", Value::Null),
        ("m6", json!("M6")),
        ("down_m6", json!("-M6")),
        ("remove", json!("P1")),
        ("comma", json!("7*M5 - 4*P8")),
        ("beyond_named", json!("100*M5 - 57*P8")),
        ("m3", json!("m3")),
    ] {
        let mut fields =
            json!({"source_state": states.keyed_before, "state": states.keyed, "at": editor_at});
        if !expression.is_null() {
            fields["expression"] = expression;
        }
        r.bridge(label, &op("relative_key_editor", fields), None);
    }
    r.bridge("existing_other_tuning", &op("relative_key_editor", json!({"source_state": states.keyed_before, "state": states.keyed, "at": editor_at, "expression": "M2"})), None);
    r.bridge("absolute_pitch", &op("relative_key_editor", json!({"source_state": states.keyed_before, "state": states.keyed, "at": editor_at, "expression": "C4"})), Some(false));
    r.bridge("source_equals_state", &op("relative_key_editor", json!({"source_state": states.keyed, "state": states.keyed, "at": editor_at, "expression": "M6"})), Some(false));
    r.bridge("non_string_expression", &op("relative_key_editor", json!({"source_state": states.keyed_before, "state": states.keyed, "at": editor_at, "expression": 5})), Some(false));

    // Context assembly.
    let config_plain = states.plain["configuration"].clone();
    let mut config_696 = config_plain.clone();
    config_696["generator_cents"] = json!(696.578);
    let timeline_plain = states.plain["reference_timeline"].clone();
    let timeline_keyed = states.keyed["reference_timeline"].clone();
    let history = json!([{"at": at(0, 1), "configuration": config_plain}, {"at": at(7, 8), "configuration": config_696}]);
    for (label, timeline, when) in [
        ("plain_t0", &timeline_plain, at(0, 1)),
        ("keyed_t0", &timeline_keyed, at(0, 1)),
        ("keyed_t7_8", &timeline_keyed, at(7, 8)),
        ("keyed_t15_16", &timeline_keyed, at(15, 16)),
    ] {
        r.bridge(
            label,
            &op(
                "staff_request",
                json!({"configurations": history, "reference_timeline": timeline, "at": when}),
            ),
            Some(true),
        );
    }
    r.bridge(
        "empty_history",
        &op(
            "staff_request",
            json!({"configurations": [], "reference_timeline": timeline_plain, "at": at(0, 1)}),
        ),
        Some(false),
    );
    r.bridge("duplicate_time", &op("staff_request", json!({"configurations": [{"at": at(0, 1), "configuration": config_696}, {"at": at(0, 1), "configuration": config_696}], "reference_timeline": timeline_plain, "at": at(0, 1)})), Some(false));
    let mut with_reference = config_696.clone();
    with_reference["reference"] = json!({"reference-pitch": {"key_number": 62}});
    r.bridge("absolute_reference", &op("staff_request", json!({"configurations": [{"at": at(0, 1), "configuration": with_reference}], "reference_timeline": timeline_plain, "at": at(0, 1)})), Some(false));

    let curves = json!([{"start": at(0, 1), "end": at(1, 2), "generator_start_cents": 700.0, "generator_end_cents": 696.0, "interpolation": "linear"}]);
    let cubic = json!([{"start": at(0, 1), "end": at(1, 2), "generator_start_cents": 700.0, "generator_end_cents": 696.0,
        "interpolation": {"cubic-bezier": {"controls": [{"time": 0.25, "value_cents": 700.0}, {"time": 0.75, "value_cents": 696.0}]}}}]);
    for (label, curve) in [("linear", &curves), ("cubic", &cubic), ("none", &json!([]))] {
        for when in [at(0, 1), at(1, 4), at(3, 4)] {
            r.bridge(
                &format!("{label}.at{}_{}", when["numerator"], when["denominator"]),
                &op(
                    "staff_request_at",
                    json!({"state": states.plain, "curves": curve, "at": when}),
                ),
                None,
            );
        }
    }
    r.bridge("backwards_curve", &op("staff_request_at", json!({"state": states.plain, "curves": [{"start": at(1, 2), "end": at(0, 1), "generator_start_cents": 700.0, "generator_end_cents": 696.0, "interpolation": "linear"}], "at": at(1, 4)})), Some(false));
    r.bridge("curve_mismatching_state", &op("staff_request_at", json!({"state": states.plain, "curves": [{"start": at(0, 1), "end": at(1, 2), "generator_start_cents": 699.0, "generator_end_cents": 696.0, "interpolation": "linear"}], "at": at(1, 4)})), Some(false));

    // Inherit a configuration.
    let mut local = config_plain.clone();
    local["extent"] = json!({"lower": note(0, -2), "upper": note(1, -2)});
    for (label, source) in [
        ("plain", states.plain["configuration"].clone()),
        ("mode", states.mode["configuration"].clone()),
        ("keyed", states.keyed["configuration"].clone()),
        ("pent", states.pentatonic["configuration"].clone()),
    ] {
        r.bridge(
            label,
            &op(
                "inherit_staff_configuration",
                json!({"state": source, "local": local}),
            ),
            Some(true),
        );
    }
    let mut local_bad = local.clone();
    local_bad["reference"] = json!("none");
    r.bridge(
        "local_with_reference",
        &op(
            "inherit_staff_configuration",
            json!({"state": states.plain["configuration"], "local": local_bad}),
        ),
        Some(false),
    );
    r.bridge(
        "no_local",
        &op(
            "inherit_staff_configuration",
            json!({"state": states.plain["configuration"]}),
        ),
        Some(false),
    );

    // Context validation: matching and mismatching.
    for (label, state) in states.all() {
        r.bridge(
            &format!("{label}.same"),
            &op(
                "validate_staff_context",
                json!({"state": state, "expected": state}),
            ),
            Some(true),
        );
    }
    let mut other_root = states.plain.clone();
    other_root["reference_timeline"]["initial"]["step"] = json!("E");
    let mut future_tuning = states.plain.clone();
    future_tuning["tunings"] =
        json!([{"at": at(1, 1), "generator_cents": 701.0, "period_cents": 1200.0}]);
    r.bridge(
        "different_root",
        &op(
            "validate_staff_context",
            json!({"state": other_root, "expected": states.plain}),
        ),
        Some(false),
    );
    r.bridge(
        "different_tuning_history",
        &op(
            "validate_staff_context",
            json!({"state": future_tuning, "expected": states.plain}),
        ),
        Some(false),
    );
    r.bridge(
        "different_time",
        &op(
            "validate_staff_context",
            json!({"state": states.keyed_before, "expected": states.keyed}),
        ),
        Some(false),
    );
    r.bridge(
        "configuration_only",
        &op(
            "validate_staff_context",
            json!({"state": states.plain["configuration"], "expected": states.plain}),
        ),
        Some(false),
    );
    r.bridge(
        "no_expected",
        &op("validate_staff_context", json!({"state": states.plain})),
        Some(false),
    );

    // Same reference.
    let mut other_pitch = states.plain.clone();
    other_pitch["reference_timeline"]["initial"] = json!({"step": "A", "alter": 0, "octave": 4});
    let mut other_tuning = other_pitch.clone();
    other_tuning["configuration"]["generator_cents"] = json!(720.0);
    other_tuning["initial_generator_cents"] = json!(720.0);
    let pairs_same = [
        ("plain_plain", &states.plain, &states.plain),
        ("plain_pitch", &states.plain, &other_pitch),
        ("pitch_tuning", &other_pitch, &other_tuning),
        ("plain_keyed", &states.plain, &states.keyed),
        ("mode_pent", &states.mode, &states.pentatonic),
    ];
    for (label, a, b) in pairs_same {
        r.bridge(
            label,
            &op("same_reference", json!({"state": a, "other_state": b})),
            Some(true),
        );
    }
    let mut numeric = other_pitch.clone();
    numeric["reference"] = json!({"reference-pitch": {"key_number": 69}});
    r.bridge(
        "numeric_reference",
        &op(
            "same_reference",
            json!({"state": numeric, "other_state": other_pitch}),
        ),
        Some(false),
    );
    r.bridge(
        "no_other",
        &op("same_reference", json!({"state": states.plain})),
        Some(false),
    );

    // Frames.
    let melodies = [
        ("empty", json!({"notes": []})),
        (
            "one_register",
            json!({"notes": [note(1, -2), note(1, -1), note(2, -2), note(3, -2)]}),
        ),
        (
            "below",
            json!({"notes": [note(0, 1), note(1, 1), note(1, -1)]}),
        ),
        (
            "two_far_registers",
            json!({"notes": [note(-2, 0), note(-2, 1), note(2, 0), note(1, 3)]}),
        ),
        ("single", json!({"notes": [note(-1, 1)]})),
    ];
    let option_sets = [
        ("no_options", Value::Null),
        ("empty_options", json!({})),
        ("elide_false", json!({"elide_empty_periods": false})),
        ("elide_true", json!({"elide_empty_periods": true})),
        ("retain_written", json!({"retain_written_extent": true})),
        (
            "retain_written_elided",
            json!({"retain_written_extent": true, "elide_empty_periods": true}),
        ),
        ("extra_cents", json!({"extra_cents": [-300.0]})),
        (
            "extra_cents_elided",
            json!({"elide_empty_periods": true, "extra_cents": [-300.0, 1500.0]}),
        ),
        (
            "min_band_periods_2",
            json!({"elide_empty_periods": true, "min_band_periods": 2}),
        ),
    ];
    for (state_label, state) in [
        ("plain700", &states.plain),
        ("mode696", &states.mode),
        ("keyed702", &states.keyed),
    ] {
        for (melody_label, melody) in &melodies {
            for (option_label, options) in &option_sets {
                for name in ["frame_for_melody", "frame_bands_for_melody"] {
                    let mut fields = json!({"state": state, "melody": melody, "declared_extent": "tonic-bounded"});
                    if !options.is_null() {
                        fields["options"] = options.clone();
                    }
                    r.bridge(
                        &format!("{state_label}.{melody_label}.{option_label}"),
                        &op(name, fields),
                        Some(true),
                    );
                }
            }
        }
        for token in ["tonic-centered", "tonic-bounded"] {
            r.bridge(
                &format!("{state_label}.centered_{token}"),
                &op(
                    "frame_for_melody",
                    json!({"state": state, "melody": melodies[1].1, "declared_extent": token}),
                ),
                None,
            );
        }
    }
    let ratio_state = {
        let mut state = states.plain.clone();
        state["configuration"]["extent"] = json!({"lower": note(-2, -1), "upper": note(-1, -2)});
        state
    };
    r.bridge("ratio_extent", &op("frame_for_melody", json!({"state": ratio_state, "melody": {"notes": [note(-2, -1)]}, "declared_extent": "tonic-bounded", "options": {"ratio_extent": {"lower": {"period": -1, "ratio": "3/2"}, "upper": {"period": 0, "ratio": "1/1"}}}})), Some(true));
    for name in ["frame_for_melody", "frame_bands_for_melody"] {
        r.bridge("bad_declared_extent", &op(name, json!({"state": states.plain, "melody": melodies[0].1, "declared_extent": "tonic-sideways"})), Some(false));
        r.bridge(
            "no_declared_extent",
            &op(
                name,
                json!({"state": states.plain, "melody": melodies[0].1}),
            ),
            Some(false),
        );
        r.bridge("options_string_flag", &op(name, json!({"state": states.plain, "melody": melodies[0].1, "declared_extent": "tonic-bounded", "options": {"elide_empty_periods": "yes"}})), Some(false));
        r.bridge("zero_band_periods", &op(name, json!({"state": states.plain, "melody": melodies[0].1, "declared_extent": "tonic-bounded", "options": {"elide_empty_periods": true, "min_band_periods": 0}})), Some(false));
        r.bridge("options_not_object", &op(name, json!({"state": states.plain, "melody": melodies[0].1, "declared_extent": "tonic-bounded", "options": 7})), Some(false));
        r.bridge("extra_cents_string", &op(name, json!({"state": states.plain, "melody": melodies[0].1, "declared_extent": "tonic-bounded", "options": {"extra_cents": "low"}})), Some(false));
    }

    // Tonic ambit and song-wide ambit.
    for (state_label, state) in [
        ("plain700", &states.plain),
        ("mode696", &states.mode),
        ("keyed702", &states.keyed),
    ] {
        for (melody_label, melody) in &melodies {
            r.bridge(
                &format!("{state_label}.{melody_label}"),
                &op("tonic_ambit", json!({"state": state, "melody": melody})),
                None,
            );
        }
    }
    r.bridge(
        "no_melody",
        &op("tonic_ambit", json!({"state": states.plain})),
        Some(false),
    );
    let spans_one = json!([{"state": states.plain, "duration": 480, "melody": melodies[1].1}]);
    let spans_two = json!([{"state": states.keyed_before, "duration": 480, "melody": melodies[1].1}, {"state": states.keyed, "duration": 960, "melody": melodies[3].1}]);
    let spans_three = json!([{"state": states.mode, "duration": 240, "melody": melodies[2].1}, {"state": states.pentatonic, "duration": 240, "melody": melodies[4].1}]);
    for (label, spans) in [
        ("one", &spans_one),
        ("two", &spans_two),
        ("three", &spans_three),
    ] {
        r.bridge(
            label,
            &op("songwide_tonic_ambit", json!({"spans": spans})),
            None,
        );
    }
    r.bridge(
        "zero_duration",
        &op(
            "songwide_tonic_ambit",
            json!({"spans": [{"state": states.plain, "duration": 0, "melody": melodies[1].1}]}),
        ),
        Some(false),
    );
    r.bridge(
        "no_spans",
        &op("songwide_tonic_ambit", json!({"spans": []})),
        Some(false),
    );

    // Section frame alignment.
    let whole = json!([{"lower_cents": 0.0, "upper_cents": 1200.0, "whole": true}]);
    let partial = json!([{"lower_cents": 0.0, "upper_cents": 1400.0, "whole": false}]);
    for (label, state, sections, gaps) in [
        (
            "plain_whole_gaps_kept",
            &states.plain,
            json!([{"state": states.plain, "segments": whole}]),
            true,
        ),
        (
            "plain_partial",
            &states.plain,
            json!([{"state": states.plain, "segments": partial}]),
            false,
        ),
        (
            "keyed_two_sections",
            &states.keyed,
            json!([{"state": states.keyed_before, "segments": whole}, {"state": states.keyed, "segments": whole}]),
            false,
        ),
        (
            "keyed_two_sections_gaps",
            &states.keyed,
            json!([{"state": states.keyed_before, "segments": partial}, {"state": states.keyed, "segments": whole}]),
            true,
        ),
        (
            "mode_pent",
            &states.mode,
            json!([{"state": states.mode, "segments": whole}, {"state": states.pentatonic, "segments": partial}]),
            false,
        ),
    ] {
        r.bridge(
            label,
            &op(
                "align_section_frames",
                json!({"state": state, "sections": sections, "preserve_gaps": gaps}),
            ),
            Some(true),
        );
    }
    r.bridge("negative_upper", &op("align_section_frames", json!({"state": states.plain, "sections": [{"state": states.plain, "segments": [{"lower_cents": 0.0, "upper_cents": -1, "whole": false}]}], "preserve_gaps": false})), Some(false));
    r.bridge("gaps_not_boolean", &op("align_section_frames", json!({"state": states.plain, "sections": [{"state": states.plain, "segments": whole}], "preserve_gaps": null})), Some(false));

    // Plug-in profile transaction.
    for (label, state) in states.all() {
        r.bridge(&format!("{label}.slot1"), &op("vst3_profile_transaction", json!({"state": state, "slot": 1, "generation": 4294967295u32, "sample_offset": 17})), Some(true));
        r.bridge(
            &format!("{label}.slot0"),
            &op(
                "vst3_profile_transaction",
                json!({"state": state, "slot": 0, "generation": 0, "sample_offset": 0}),
            ),
            None,
        );
        r.bridge(
            &format!("{label}.slot7"),
            &op(
                "vst3_profile_transaction",
                json!({"state": state, "slot": 7, "generation": 12, "sample_offset": 480}),
            ),
            None,
        );
    }
    r.bridge(
        "slot_missing",
        &op(
            "vst3_profile_transaction",
            json!({"state": states.plain, "generation": 1, "sample_offset": 0}),
        ),
        Some(false),
    );
    r.bridge("slot_out_of_range", &op("vst3_profile_transaction", json!({"state": states.plain, "slot": 4294967296u64, "generation": 1, "sample_offset": 0})), Some(false));
    r.bridge(
        "slot_huge",
        &op(
            "vst3_profile_transaction",
            json!({"state": states.plain, "slot": 1000, "generation": 1, "sample_offset": 0}),
        ),
        None,
    );

    // MusicXML version 5 writers and readers.
    let timelines = [
        ("plain", states.plain["reference_timeline"].clone()),
        ("keyed", states.keyed["reference_timeline"].clone()),
        (
            "flat_root_two_changes",
            json!({"schema": "melostaff-reference-v1", "initial": {"step": "D", "alter": -1, "octave": 4}, "events": [{"at": at(7, 8), "interval": note(-4, 7)}, {"at": at(15, 8), "interval": note(-3, 5)}]}),
        ),
    ];
    for (label, timeline) in &timelines {
        let xml = r.bridge(
            label,
            &op(
                "musicxml_reference_v5_xml",
                json!({"reference_timeline": timeline}),
            ),
            Some(true),
        );
        if let Some(text) = xml["result"].as_str() {
            let wrapped = wrap_fragment(text);
            r.bridge(
                label,
                &op("musicxml_reference_v5_json", json!({"xml": wrapped})),
                Some(true),
            );
            r.bridge(
                &format!("{label}.wrong_namespace"),
                &op(
                    "musicxml_reference_v5_json",
                    json!({"xml": wrapped.replace("musicxml:5", "musicxml:4")}),
                ),
                Some(false),
            );
            r.bridge(&format!("{label}.extra_pitch_attribute"), &op("musicxml_reference_v5_json", json!({"xml": wrapped.replace("</melo:reference-timeline>", "<melo:initial-pitch step=\"C\" alter=\"0\" octave=\"4\"/></melo:reference-timeline>")})), Some(false));
        }
    }
    r.bridge("numeric_initial", &op("musicxml_reference_v5_xml", json!({"reference_timeline": {"schema": "melostaff-reference-v1", "initial": {"key_number": 61}, "events": []}})), Some(false));
    r.bridge(
        "no_xml",
        &op("musicxml_reference_v5_json", json!({})),
        Some(false),
    );

    for (label, state) in states.all() {
        let configuration = &state["configuration"];
        for (variant, number, shared) in [
            ("staff2", Some(2), false),
            ("staff1", Some(1), false),
            ("shared", None, true),
            ("unnumbered", None, false),
        ] {
            let mut fields = json!({"state": configuration, "shared": shared});
            if let Some(number) = number {
                fields["staff_number"] = json!(number);
            }
            let xml = r.bridge(
                &format!("{label}.{variant}"),
                &op("musicxml_configuration_v5_xml", fields),
                Some(true),
            );
            if let Some(text) = xml["result"].as_str() {
                r.bridge(
                    &format!("{label}.{variant}"),
                    &op(
                        "musicxml_configuration_v5_json",
                        json!({"xml": wrap_fragment(text)}),
                    ),
                    if shared { None } else { Some(true) },
                );
            }
        }
    }
    r.bridge(
        "staff_zero",
        &op(
            "musicxml_configuration_v5_xml",
            json!({"state": states.plain["configuration"], "staff_number": 0}),
        ),
        Some(false),
    );
    let corruption_source = r.bridge(
        "for_corruption",
        &op(
            "musicxml_configuration_v5_xml",
            json!({"state": states.plain["configuration"], "staff_number": 2}),
        ),
        Some(true),
    );
    let configuration_xml = corruption_source["result"]
        .as_str()
        .unwrap_or("")
        .to_string();
    if !configuration_xml.is_empty() {
        let wrapped = wrap_fragment(&configuration_xml);
        r.bridge("embedded_reference", &op("musicxml_configuration_v5_json", json!({"xml": wrapped.replace("</melo:staff-state>", "<melo:reference><melo:none/></melo:reference></melo:staff-state>")})), Some(false));
        r.bridge("duplicate_mode_rotation", &op("musicxml_configuration_v5_json", json!({"xml": wrapped.replace("<melo:mode-rotation>0</melo:mode-rotation>", "<melo:mode-rotation>0</melo:mode-rotation><melo:mode-rotation>1</melo:mode-rotation>")})), Some(false));
    }
    let mut with_reference_cfg = states.plain["configuration"].clone();
    with_reference_cfg["reference"] = json!({"reference-pitch": {"key_number": 62}});
    r.bridge(
        "configuration_with_reference",
        &op(
            "musicxml_configuration_v5_xml",
            json!({"state": with_reference_cfg}),
        ),
        Some(false),
    );
    r.bridge(
        "no_xml",
        &op("musicxml_configuration_v5_json", json!({})),
        Some(false),
    );

    // MusicXML enrichment.
    let source = ENRICHMENT_SOURCE;
    for (label, generator) in [
        ("700", 700.0),
        ("equal7", 4800.0 / 7.0),
        ("720", 720.0),
        ("696_578", 696.578),
    ] {
        let mut config = states.plain["configuration"].clone();
        config["generator_cents"] = json!(generator);
        let timeline = json!({"schema": "melo.musicxml-enrichment.v5",
            "reference_timeline": {"schema": "melostaff-reference-v1", "initial": {"step": "D", "alter": 0, "octave": 4}, "events": [{"at": at(1, 4), "interval": note(-1, 3)}]},
            "states": [{"measure_index": 1, "offset_divisions": 0, "configuration": config}]});
        r.bridge(
            label,
            &op(
                "musicxml_enrich_v5",
                json!({"musicxml": source, "timeline": timeline}),
            ),
            Some(true),
        );
    }
    let mut two_states = json!({"schema": "melo.musicxml-enrichment.v5",
        "reference_timeline": {"schema": "melostaff-reference-v1", "initial": {"step": "E", "alter": -1, "octave": 4}, "events": []},
        "states": [{"measure_index": 1, "offset_divisions": 0, "configuration": states.plain["configuration"]},
                   {"measure_index": 2, "offset_divisions": 0, "configuration": states.mode["configuration"]}]});
    r.bridge(
        "two_states",
        &op(
            "musicxml_enrich_v5",
            json!({"musicxml": source, "timeline": two_states}),
        ),
        Some(true),
    );
    two_states["states"][0]["configuration"]["reference"] = json!("none");
    r.bridge(
        "absolute_reference",
        &op(
            "musicxml_enrich_v5",
            json!({"musicxml": source, "timeline": two_states}),
        ),
        Some(false),
    );
    r.bridge(
        "no_timeline",
        &op("musicxml_enrich_v5", json!({"musicxml": source})),
        Some(false),
    );
    r.bridge(
        "no_musicxml",
        &op("musicxml_enrich_v5", json!({"timeline": two_states})),
        Some(false),
    );

    // Chord evidence and bass suffix.
    let fixtures = root.join("Libraries/melo/crates/melo-api/tests/fixtures");
    let performed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures.join("chord-evidence.json"))
            .expect("chord evidence fixture"),
    )
    .expect("fixture JSON");
    let harmonic: Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures.join("harmonic-evidence.json"))
            .expect("harmonic evidence fixture"),
    )
    .expect("fixture JSON");
    let performed_name = performed["naming"]["name"]
        .as_str()
        .expect("name")
        .to_string();
    let performed_live: Vec<Value> = performed["observation"]["notes"].as_array().expect("notes").iter().map(|p| json!({"offset": "18", "duration": "1/2", "n_per": p["n_per"], "n_gen": p["n_gen"], "height": p["height"]})).collect();
    let mut released = performed_live.clone();
    released[0]["duration"] = json!("1/4");
    let mut moved_register = performed_live.clone();
    moved_register[0]["n_per"] = json!(99);
    let mut reordered_bass = performed_live.clone();
    reordered_bass[1]["height"] = json!(1.0);
    r.bridge(
        "performed_no_live",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": performed_name}),
        ),
        Some(true),
    );
    r.bridge("performed_exact_live", &op("chord_evidence_validate", json!({"evidence": performed, "name": performed_name, "live": performed_live, "offset": "36/2"})), Some(true));
    r.bridge(
        "performed_live_no_offset",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": performed_name, "live": performed_live}),
        ),
        Some(true),
    );
    r.bridge(
        "performed_released_early",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": performed_name, "live": released}),
        ),
        Some(false),
    );
    r.bridge(
        "performed_register_changed",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": performed_name, "live": moved_register}),
        ),
        Some(false),
    );
    r.bridge(
        "performed_bass_reordered",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": performed_name, "live": reordered_bass}),
        ),
        Some(false),
    );
    r.bridge("performed_moved_offset", &op("chord_evidence_validate", json!({"evidence": performed, "name": performed_name, "live": performed_live, "offset": "19"})), Some(false));
    r.bridge(
        "performed_wrong_name",
        &op(
            "chord_evidence_validate",
            json!({"evidence": performed, "name": "Re5"}),
        ),
        Some(false),
    );
    let mut broken = performed.clone();
    broken["interval"]["duration"] = json!("1/0");
    r.bridge(
        "performed_zero_denominator",
        &op(
            "chord_evidence_validate",
            json!({"evidence": broken, "name": performed_name}),
        ),
        Some(false),
    );
    let mut unbound = performed.clone();
    unbound["naming"]["native_input"]["notes_ngen"] = json!([0]);
    r.bridge(
        "performed_unbound_members",
        &op(
            "chord_evidence_validate",
            json!({"evidence": unbound, "name": performed_name}),
        ),
        Some(false),
    );
    let harmonic_live: Vec<Value> = harmonic["observations"].as_array().expect("observations").iter().flat_map(|item| item["observation"]["notes"].as_array().expect("notes").iter().map(|p| json!({"offset": item["interval"]["offset"], "duration": item["interval"]["duration"], "n_per": p["n_per"], "n_gen": p["n_gen"], "height": p["height"]})).collect::<Vec<_>>()).collect();
    r.bridge(
        "harmonic_no_live",
        &op(
            "chord_evidence_validate",
            json!({"evidence": harmonic, "name": "Ri:m3³"}),
        ),
        Some(true),
    );
    r.bridge(
        "harmonic_live",
        &op(
            "chord_evidence_validate",
            json!({"evidence": harmonic, "name": "Ri:m3³", "live": harmonic_live, "offset": "18"}),
        ),
        Some(true),
    );
    r.bridge(
        "harmonic_wrong_name",
        &op(
            "chord_evidence_validate",
            json!({"evidence": harmonic, "name": "Re5", "live": harmonic_live, "offset": "18"}),
        ),
        Some(false),
    );
    let mut harmonic_gap = harmonic.clone();
    harmonic_gap["observations"]
        .as_array_mut()
        .expect("observations")
        .pop();
    r.bridge(
        "harmonic_gap",
        &op(
            "chord_evidence_validate",
            json!({"evidence": harmonic_gap, "name": "Ri:m3³"}),
        ),
        Some(false),
    );
    let mut harmonic_changed = harmonic_live.clone();
    harmonic_changed[0]["duration"] = json!("1/4");
    r.bridge(
        "harmonic_stale_live",
        &op(
            "chord_evidence_validate",
            json!({"evidence": harmonic, "name": "Ri:m3³", "live": harmonic_changed}),
        ),
        Some(false),
    );
    r.bridge(
        "not_evidence",
        &op(
            "chord_evidence_validate",
            json!({"evidence": {"schema": "other"}, "name": "Do5"}),
        ),
        Some(false),
    );
    r.bridge(
        "no_name",
        &op("chord_evidence_validate", json!({"evidence": performed})),
        Some(false),
    );

    for name in [
        "Re:So7/3",
        "Do5/3",
        "Do:So5+A11/M7",
        "Ti:m3³/d7",
        "Mi:So7+m9",
        "Do5/5",
        "Fi@Te:M3²",
        "?@DoReSo",
        "Do5",
        "Fa:Do5/5",
    ] {
        r.bridge(
            &format!("accept_{name}"),
            &op("chord_bass_suffix_validate", json!({"name": name})),
            None,
        );
    }
    for name in [
        "Do:So5+Fi/Ti",
        "Ti:m3³/Le",
        "Re:Fa5+Me/3",
        "Fi@Te:M3²+La,Ti/Re",
        "Re:So7/Fi",
        "Do5/Mi",
        "Do5/8",
        "Do5/03",
        "Ti:m3³/3",
        "Do5/3/5",
        "Do5/",
        "Do5 /3",
    ] {
        r.bridge(
            &format!("refuse_{name}"),
            &op("chord_bass_suffix_validate", json!({"name": name})),
            Some(false),
        );
    }
    r.bridge(
        "no_name",
        &op("chord_bass_suffix_validate", json!({})),
        Some(false),
    );
}
