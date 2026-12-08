// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Score's editing behaviour (`KERN-012`): keyboard stepping
//! (`step_pitch`), the change panel's option list (`state_change_options`)
//! and applying one panel choice (`apply_state_change`). These facts were
//! asserted against the Kernel's own editing functions until 2026-11-14,
//! when the behaviour moved into this crate; each assertion below drives the
//! bridge operation exactly as the Score does. The sweeps at the end cover
//! more tunings, mode rotations, collection rotations and key changes than
//! the original tests.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{CStr, CString};

const DO: i32 = -2;
const RE: i32 = 0;
const MI: i32 = 2;
const LA: i32 = 1;
const TI: i32 = 3;
const SO: i32 = -1;

const WHITE: [&str; 7] = ["M2", "m2", "M2", "M2", "M2", "m2", "M2"];

fn call(request: &Value) -> Value {
    let text = CString::new(request.to_string()).unwrap();
    let pointer = melo_musescore_bridge::melo_musescore_bridge_request(text.as_ptr());
    let reply = unsafe { CStr::from_ptr(pointer) }.to_str().unwrap().to_string();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(pointer) };
    serde_json::from_str(&reply).unwrap()
}

fn op(name: &str, fields: Value) -> Value {
    let mut request = fields;
    request["abi"] = json!(2);
    request["op"] = json!(name);
    call(&request)
}

fn result(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    reply["result"].clone()
}

fn refusal(reply: &Value) -> &str {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"].as_str().unwrap()
}

/// A staff request: 12-TET by default, Re0 = D4, the White Notes, Do mode.
fn state_with(
    generator: f64,
    mode_rotation: u32,
    collection_rotation: i32,
    scale: &[&str],
    key_change: bool,
) -> Value {
    let events = if key_change {
        json!([{"at": {"numerator": 7, "denominator": 8}, "interval": {"nPer": -1, "nGen": 3}}])
    } else {
        json!([])
    };
    let at = if key_change {
        json!({"numerator": 7, "denominator": 8})
    } else {
        json!({"numerator": 0, "denominator": 1})
    };
    json!({
        "schema": "melostaff-request-v3",
        "configuration": {
            "schema": "melostaff-v3",
            "scale": scale,
            "collection_rotation": collection_rotation,
            "mode_rotation": mode_rotation,
            "generator_cents": generator,
            "period_cents": 1200.0,
            "embedding": {"large_steps": 5, "small_steps": 2},
            "extent": {"lower": {"nPer": 1, "nGen": -2}, "upper": {"nPer": 2, "nGen": -2}},
            "tonic_ambit": "tonic-bounded"
        },
        "reference_timeline": {
            "schema": "melostaff-reference-v1",
            "initial": {"step": "D", "alter": 0, "octave": 4},
            "events": events
        },
        "at": at,
        "initial_generator_cents": generator,
        "initial_period_cents": 1200.0,
        "tunings": []
    })
}

fn base() -> Value {
    state_with(700.0, 0, 0, &WHITE, false)
}

fn note(n_per: i32, n_gen: i32) -> Value {
    json!({"nPer": n_per, "nGen": n_gen})
}

fn step(state: &Value, current: Value, up: bool, domain: &str) -> Value {
    op(
        "step_pitch",
        json!({"state": state, "current": current, "up": up, "domain": domain}),
    )
}

fn cents(state: &Value, n_per: i32, n_gen: i32) -> f64 {
    result(op(
        "note_cents_above_extent_lower",
        json!({"state": state, "nPer": n_per, "nGen": n_gen}),
    ))
    .as_f64()
    .unwrap()
}

fn identity(hit: &Value) -> (i64, i64) {
    (hit["nPer"].as_i64().unwrap(), hit["nGen"].as_i64().unwrap())
}

fn options(state: &Value) -> Value {
    result(op("state_change_options", json!({"state": state, "pack_id": "melo-canonical-solfa"})))
}

fn apply(state: &Value, choice: &str) -> Value {
    op("apply_state_change", json!({"state": state, "choice": choice}))
}

fn applied(state: &Value, choice: &str) -> Value {
    result(apply(state, choice))
}

fn tonic_label(state: &Value) -> Value {
    result(op("tonic_pitch_label", json!({"state": state})))
}

fn change_kinds(old: &Value, new: &Value) -> Value {
    result(op("change_indicator", json!({"old_state": old, "new_state": new, "pack_id": "melo-canonical-solfa"})))["kinds"].clone()
}

// ---------------------------------------------------------------- step_pitch

#[test]
fn lattice_step_is_strictly_directional_and_nearest() {
    // Lattice coordinates are relative to Re0 = D4: C4 is (1, Do), C#4 is
    // (-3, 5), Db4 is (4, -7), B3 is (-2, Ti), D4 is (0, Re).
    let s = base();
    let c4 = note(1, DO);
    let up = result(step(&s, c4.clone(), true, "lattice"));
    assert!(up["cents_above_extent_lower"].as_f64().unwrap() > cents(&s, 1, DO));
    assert_eq!(identity(&up), (-3, 5), "C#4 (front order over the coincident Db4)");
    assert_eq!(up["compatibility_pitch"]["step"], "C");
    assert_eq!(up["compatibility_pitch"]["alter"], 1);
    let down = result(step(&s, c4.clone(), false, "lattice"));
    assert!(down["cents_above_extent_lower"].as_f64().unwrap() < cents(&s, 1, DO));
    assert_eq!(identity(&down), (-2, i64::from(TI)), "B3");
    // Never the current pitch, even where identities collide in cents.
    let from_csharp = result(step(&s, note(-3, 5), true, "lattice"));
    assert_eq!(
        identity(&from_csharp),
        (0, i64::from(RE)),
        "C#4 up -> D4 (not Db4, same height)"
    );
    // Non-12-TET (quarter-comma meantone 696.578): the coincidences split and
    // the extreme classes of the 35-class vocabulary fall between the naturals,
    // so the nearest realizable pitch above C4 is NOT C#4 - it is whatever
    // class sits closest above (the Kernel found nGen 17). The contract is
    // "strictly above, nearest, realizable"; the answer is the Kernel's.
    let mt = state_with(696.578, 0, 0, &WHITE, false);
    let hit = result(step(&mt, c4, true, "lattice"));
    let c4_cents = cents(&mt, 1, DO);
    let hit_cents = hit["cents_above_extent_lower"].as_f64().unwrap();
    assert!(hit_cents > c4_cents);
    assert!(hit_cents < cents(&mt, -3, 5), "closer than C#4");
    for n_gen in -17..=17 {
        for n_per in -6..=6 {
            let c = cents(&mt, n_per, n_gen);
            if c > c4_cents + 1e-6 {
                assert!(
                    c >= hit_cents - 1e-6,
                    "({n_per},{n_gen}) is a nearer realizable pitch"
                );
            }
        }
    }
}

#[test]
fn collection_step_walks_the_placed_collection_across_period_boundaries() {
    let s = base();
    let up = result(step(&s, note(1, DO), true, "collection"));
    assert_eq!(identity(&up), (0, i64::from(RE)), "C4 -> D4");
    let up2 = result(step(&s, note(-2, TI), true, "collection"));
    assert_eq!(
        identity(&up2),
        (1, i64::from(DO)),
        "B3 -> C4 crosses the period boundary"
    );
    let down = result(step(&s, note(1, DO), false, "collection"));
    assert_eq!(identity(&down), (-2, i64::from(TI)), "C4 -> B3");
    // A chromatic note steps to the adjacent member in the direction asked.
    let from_csharp = result(step(&s, note(-3, 5), true, "collection"));
    assert_eq!(identity(&from_csharp), (0, i64::from(RE)));
    let from_csharp_down = result(step(&s, note(-3, 5), false, "collection"));
    assert_eq!(identity(&from_csharp_down), (1, i64::from(DO)));
    // Parallel Minor Notes: the collection is rotated, so Re steps to Me.
    let minor = state_with(700.0, 0, -3, &WHITE, false);
    let up = result(step(&minor, note(0, RE), true, "collection"));
    assert_eq!(identity(&up), (3, i64::from(MI - 7)), "D4 -> Eb4 (Me)");
}

#[test]
fn period_step_moves_one_whole_period_preserving_the_class() {
    let s = base();
    let up = result(step(&s, note(0, LA), true, "period"));
    assert_eq!(identity(&up), (1, i64::from(LA)));
    assert!(
        (up["cents_above_extent_lower"].as_f64().unwrap() - cents(&s, 0, LA) - 1200.0).abs() < 1e-9
    );
    let down = result(step(&s, note(0, LA), false, "period"));
    assert_eq!(identity(&down), (-1, i64::from(LA)));
    assert_eq!(down["compatibility_pitch"]["step"], "A");
}

#[test]
fn step_pitch_rejects_out_of_scope_and_invalid_input() {
    let s = base();
    for domain in ["lattice", "collection", "period"] {
        let reply = step(&s, note(0, 18), true, domain);
        assert_eq!(refusal(&reply), "nGen = 18 is outside MeloPresto scope [-17, +17]");
        assert_eq!(reply["code"], "theory.note_class.out_of_scope");
        assert_eq!(reply["fields"]["value"], 18);
    }
    let mut bad = base();
    bad["configuration"]["period_cents"] = json!(1201.0);
    let reply = step(&bad, note(0, DO), true, "lattice");
    assert_eq!(refusal(&reply), "The period must be 1200 cents, not 1201.");
    assert_eq!(reply["code"], "staff.period.not_1200");
    assert_eq!(reply["fields"]["value"], 1201.0);
}

#[test]
fn step_pitch_refuses_in_the_scores_own_words() {
    let s = base();
    assert_eq!(
        refusal(&step(&s, note(1, DO), true, "midi")),
        "unknown step domain \"midi\" (lattice | collection | period)"
    );
    assert_eq!(
        refusal(&op("step_pitch", json!({"state": s, "current": note(1, DO), "domain": "lattice"}))),
        "step_pitch needs up (bool)"
    );
    assert_eq!(
        refusal(&op("step_pitch", json!({"state": s, "current": note(1, DO), "up": true}))),
        "step_pitch needs domain (lattice|collection|period)"
    );
    assert_eq!(
        refusal(&op("step_pitch", json!({"state": s, "up": true, "domain": "lattice"}))),
        "step_pitch needs current (a note with integer nPer and nGen)"
    );
}

// ---------------------------------------------------- state change options

#[test]
fn options_enumerate_only_tonics_rotations_and_cycles() {
    let s = base();
    let o = options(&s);
    assert_eq!(o["schema"], "melo.state-change-options.v1");
    let tonics: Vec<i64> = o["tonics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["nGen"].as_i64().unwrap())
        .collect();
    assert_eq!(
        tonics,
        vec![DO, RE, MI, -3, SO, LA, TI].into_iter().map(i64::from).collect::<Vec<_>>(),
        "canonical degree order Do Re Mi Fa So La Ti"
    );
    assert_eq!(o["tonics"][0]["current"], true);
    assert_eq!(o["tonics"][5]["current"], false);
    assert_eq!(o["tonics"][5]["id"], "mode:1");
    for field in ["key_targets", "reference_bound", "bind_forms"] {
        assert!(o.get(field).is_none());
    }
    // Rotations: every valid collection rotation, current one flagged, members listed.
    let rotations = o["rotations"].as_array().unwrap();
    let find = |id: &str| rotations.iter().find(|r| r["id"] == id);
    assert!(find("scale:rotation:-3").is_some());
    assert_eq!(find("scale:rotation:0").unwrap()["current"], true);
    let minor = find("scale:rotation:-3").unwrap();
    assert!(
        minor["members"].as_array().unwrap().iter().any(|m| m["nGen"] == MI - 7),
        "Me is a member of the parallel minor"
    );
    // Cycles: the Kernel catalogue, current one flagged.
    let cycles = o["cycles"].as_array().unwrap();
    let cycle = |id: &str| cycles.iter().find(|c| c["id"] == id).unwrap();
    assert_eq!(cycle("scale:cycle:diatonic")["current"], true);
    assert_eq!(cycle("scale:cycle:major-pentatonic")["current"], false);
    let names: Vec<&str> = cycles.iter().map(|c| c["label"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["diatonic", "major-pentatonic", "harmonic-minor", "double-harmonic-minor", "blues-hexatonic"]
    );
}

#[test]
fn retired_numeric_binding_and_key_targets_are_not_offered() {
    let value = options(&base());
    for field in ["key_targets", "reference_bound", "bind_forms"] {
        assert!(value.get(field).is_none());
    }
}

// Tonic options are Re0-chain classes (mode:<nGen>): La is nGen 1.
#[test]
fn tonic_options_are_labelled_by_chain_class() {
    let o = options(&base());
    let tonics = o["tonics"].as_array().expect("tonics");
    let la = tonics.iter().find(|t| t["nGen"] == 1).expect("La tonic");
    assert_eq!(la["label"], "La");
    let d = tonics.iter().find(|t| t["nGen"] == -2).expect("Do tonic");
    assert_eq!(d["label"], "Do");
    // Rotation and cycle members carry the same canonical-solfa labels.
    for member in o["rotations"][17]["members"].as_array().unwrap() {
        assert!(member["label"].as_str().is_some_and(|label| !label.is_empty()));
    }
}

// Owner ruling 2026-08-17 (1a): the JiMS Double Harmonic Minor is the
// two-A2 scale centred on Re - Re Me Fi So La Te Di.
#[test]
fn double_harmonic_minor_is_in_the_catalogue_centred_on_re() {
    let s = base();
    let o = options(&s);
    let dhm = o["cycles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "scale:cycle:double-harmonic-minor")
        .expect("double harmonic minor offered");
    let mut members: Vec<i64> = dhm["members"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["nGen"].as_i64())
        .collect();
    members.sort();
    assert_eq!(members, vec![-5, -4, -1, 0, 1, 4, 5], "Me Te So Re La Fi Di");
    let new = applied(&s, "scale:cycle:double-harmonic-minor");
    assert_eq!(
        new["configuration"]["scale"],
        json!(["m2", "A2", "m2", "M2", "m2", "A2", "m2"])
    );
}

// ------------------------------------------------------ apply state change

#[test]
fn mode_change_selects_the_tonic_by_identity_and_preserves_everything_else() {
    let s = base();
    let la = applied(&s, "mode:1");
    assert_eq!(la["configuration"]["mode_rotation"], 5);
    assert_eq!(la["configuration"]["scale"], s["configuration"]["scale"]);
    assert_eq!(la["reference_timeline"], s["reference_timeline"]);
    assert_eq!(la["configuration"]["tonic_ambit"], s["configuration"]["tonic_ambit"]);
    assert_eq!(tonic_label(&la)["nGen"], LA);
    // The M5 mode-change semantics fall out unchanged.
    assert_eq!(change_kinds(&s, &la), json!(["mode"]));
    // Not a member -> rejected; same tonic -> unchanged state (no-op is legal here).
    assert_eq!(
        refusal(&apply(&s, "mode:5")),
        "nGen 5 is not a member of the placed collection"
    );
    assert_eq!(applied(&s, "mode:-2"), s);
}

#[test]
fn relative_key_changes_preserve_the_authored_interval() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let next = state_with(generator, 0, 0, &WHITE, true);
        let mut initial = next.clone();
        initial["at"] = json!({"numerator": 0, "denominator": 1});
        let both = applied(&next, "mode:1");
        assert_eq!(both["reference_timeline"], next["reference_timeline"]);
        assert_eq!(both["at"], next["at"]);
        assert_eq!(change_kinds(&initial, &both), json!(["key", "mode"]));
    }
}

#[test]
fn effective_state_cannot_assign_initial_or_modulation_pitches() {
    let s = base();
    for command in ["key:0:1", "bind:reference-pitch:62", "bind:pitch-class:2", "bind:frequency-hz:293.665"] {
        assert_eq!(
            refusal(&apply(&s, command)),
            "Edit the canonical initial spelling or a separate relative key event; an effective reference cannot be assigned.",
            "{command}"
        );
    }
    assert_eq!(s, base());
}

#[test]
fn scale_changes_rotate_the_collection_or_pick_a_catalogue_cycle() {
    let s = base();
    let minor = applied(&s, "scale:rotation:-3");
    assert_eq!(minor["configuration"]["collection_rotation"], -3);
    assert_eq!(minor["configuration"]["mode_rotation"], 0);
    assert_eq!(change_kinds(&s, &minor), json!(["scale"]));
    let penta = applied(&s, "scale:cycle:major-pentatonic");
    assert_eq!(penta["configuration"]["scale"], json!(["M2", "m3", "M2", "m3", "M2"]));
    assert_eq!(op("validate", json!({"state": penta})), json!({"ok": true, "result": true}));
    assert_eq!(
        refusal(&apply(&s, "scale:cycle:no-such-cycle")),
        "unknown interval cycle 'no-such-cycle'"
    );
    // The rotation leaves the 35-class vocabulary; the Kernel's refusal passes through.
    let reply = apply(&s, "scale:rotation:40");
    assert_eq!(refusal(&reply), "nGen = 40 is outside MeloPresto scope [-17, +17]");
    assert_eq!(reply["code"], "theory.note_class.out_of_scope");
    assert_eq!(reply["fields"]["value"], 40);
}

#[test]
fn foreign_or_malformed_choice_ids_are_rejected() {
    let s = base();
    for id in [
        "",
        "mode",
        "mode:x",
        "key:1",
        "bind:reference-pitch",
        "scale:",
        "tuning:700",
        "mode:1:extra",
    ] {
        assert_eq!(apply(&s, id)["ok"], false, "{id:?} must be rejected");
    }
    let sentence = |id: &str| refusal(&apply(&s, id)).to_string();
    assert_eq!(sentence(""), "unknown state change ''");
    assert_eq!(sentence("mode"), "unknown state change 'mode'");
    assert_eq!(sentence("mode:x"), "state change tonic 'x' is not an integer");
    assert_eq!(sentence("scale:rotation:x"), "state change collection rotation 'x' is not an integer");
    assert_eq!(sentence("scale:"), "unknown state change 'scale:'");
    assert_eq!(sentence("tuning:700"), "unknown state change 'tuning:700'");
    assert_eq!(sentence("mode:1:extra"), "unknown state change 'mode:1:extra'");
    assert_eq!(sentence("notation:concert"), "unknown state change 'notation:concert'");
    assert_eq!(sentence("notation:movable"), "unknown state change 'notation:movable'");
}

#[test]
fn a_state_the_kernel_cannot_read_is_refused_in_the_kernels_words() {
    let mut bad = base();
    bad["configuration"]["period_cents"] = json!(1201.0);
    let expected = "The period must be 1200 cents, not 1201.";
    assert_eq!(refusal(&apply(&bad, "mode:1")), expected);
    assert_eq!(apply(&bad, "mode:1")["code"], "staff.period.not_1200");
    assert_eq!(refusal(&apply(&bad, "zzz")), expected);
    assert_eq!(refusal(&op("state_change_options", json!({"state": bad, "pack_id": "melo-canonical-solfa"}))), expected);
    assert_eq!(
        refusal(&op("apply_state_change", json!({"state": base()}))),
        "apply_state_change needs a choice id"
    );
}

// Reference edits stay on the canonical timeline: a mode choice keeps the
// reference context, tuning edits keep it too, and a key or binding choice is
// refused for every tuning.
#[test]
fn source_matched_choices_refuse_reference_assignment() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let state = state_with(generator, 0, 0, &WHITE, true);
        assert_eq!(apply(&state, "bind:reference-pitch:64")["ok"], false);
        assert_eq!(apply(&state, "key:0:1")["ok"], false);
    }
}

#[test]
fn extent_mode_and_tuning_operations_keep_the_reference_context() {
    let original = state_with(700.0, 0, 0, &WHITE, true);
    let mut state = original.clone();
    for choice in ["mode:1", "mode:-2"] {
        state = applied(&state, choice);
        assert_eq!(state["reference_timeline"], original["reference_timeline"]);
        assert_eq!(state["at"], original["at"]);
        assert_eq!(state["schema"], "melostaff-request-v3");
    }
    let mut text = state.to_string();
    for generator in [4800.0 / 7.0, 720.0, 700.0] {
        text = melo_api::melo_staff_state_v1_retune_generator_json(&text, generator).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["reference_timeline"], original["reference_timeline"]);
        assert_eq!(value["initial_generator_cents"], generator);
    }
    let widened = melo_api::melo_staff_state_v1_widen_extent_json(&text, 3, -2).unwrap();
    let value: Value = serde_json::from_str(&widened).unwrap();
    assert_eq!(value["reference_timeline"], original["reference_timeline"]);
    assert!(value["configuration"].get("reference").is_none());
}

#[test]
fn a_choice_keeps_the_tuning_curves_and_the_time_of_the_request() {
    let mut s = state_with(698.0, 0, 0, &WHITE, false);
    s["initial_generator_cents"] = json!(700.0);
    s["at"] = json!({"numerator": 1, "denominator": 4});
    s["generator_trajectories"] = json!([{
        "start": {"numerator": 0, "denominator": 1},
        "end": {"numerator": 1, "denominator": 2},
        "generator_start_cents": 700.0,
        "generator_end_cents": 696.0,
        "interpolation": "linear"
    }]);
    let la = applied(&s, "mode:1");
    assert_eq!(la["generator_trajectories"], s["generator_trajectories"]);
    assert_eq!(la["at"], s["at"]);
    assert_eq!(la["configuration"]["generator_cents"], 698.0);
    assert_eq!(la["configuration"]["mode_rotation"], 5);
}

// -------------------------------------------------------------------- sweeps

/// Every (tuning, mode rotation, collection rotation, key change) the sweeps
/// visit: three tunings (12-TET, quarter-comma meantone, 702 cents), three
/// mode rotations, three collection rotations, with and without a key change
/// on the reference timeline.
fn sweep_states() -> Vec<(String, Value)> {
    let mut states = Vec::new();
    for generator in [700.0, 696.578, 702.0] {
        for mode in [0_u32, 3, 5] {
            for collection in [0_i32, -3, 2] {
                for key_change in [false, true] {
                    states.push((
                        format!("g{generator} mode{mode} collection{collection} key{key_change}"),
                        state_with(generator, mode, collection, &WHITE, key_change),
                    ));
                }
            }
        }
    }
    states
}

fn cents_grid(state: &Value) -> HashMap<(i32, i32), f64> {
    let mut grid = HashMap::new();
    for n_gen in -17..=17 {
        let base = cents(state, 0, n_gen);
        for n_per in -4..=6 {
            grid.insert((n_per, n_gen), base + f64::from(n_per) * 1200.0);
        }
    }
    grid
}

fn placed_members(state: &Value) -> Vec<i32> {
    result(op("scale_dots", json!({"state": state})))
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|stack| stack["front_to_back"].as_array().unwrap().clone())
        .map(|n_gen| n_gen.as_i64().unwrap() as i32)
        .collect()
}

#[test]
fn stepping_is_strictly_directional_nearest_and_never_the_current_pitch_across_tunings() {
    let currents = [(1, DO), (1, 3), (2, -3), (0, 5), (1, -7), (0, LA)];
    for (label, state) in sweep_states() {
        let grid = cents_grid(&state);
        let members = placed_members(&state);
        for (n_per, n_gen) in currents {
            let here = grid[&(n_per, n_gen)];
            for up in [true, false] {
                let beyond = |c: f64| if up { c > here + 1e-6 } else { c < here - 1e-6 };
                let hit_of = |domain: &str| result(step(&state, note(n_per, n_gen), up, domain));
                for domain in ["lattice", "collection"] {
                    let reply = step(&state, note(n_per, n_gen), up, domain);
                    // Some far classes have no conventional spelling; the
                    // Kernel's own refusal passes through unchanged.
                    if reply["ok"] == false {
                        refusal(&reply);
                        assert!(reply["code"].as_str().unwrap().starts_with("staff."), "{label}: {reply}");
                        continue;
                    }
                    let hit = result(reply);
                    let (h_per, h_gen) = identity(&hit);
                    let hit_cents = hit["cents_above_extent_lower"].as_f64().unwrap();
                    assert!(beyond(hit_cents), "{label} {domain} up={up}: not strictly beyond the current pitch");
                    assert!(
                        (hit_cents - cents(&state, h_per as i32, h_gen as i32)).abs() < 1e-9,
                        "{label}: the reply's height is the Kernel's height of its own identity"
                    );
                    let pool: Vec<i32> = if domain == "lattice" { (-17..=17).collect() } else { members.clone() };
                    assert!(pool.contains(&(h_gen as i32)), "{label} {domain}: class outside the domain");
                    // No pool pitch lies strictly between the current height and the result.
                    for class in &pool {
                        for p in -4..=6 {
                            let c = grid[&(p, *class)];
                            if beyond(c) {
                                let nearer = if up { c < hit_cents - 1e-6 } else { c > hit_cents + 1e-6 };
                                assert!(!nearer, "{label} {domain} up={up}: ({p},{class}) is nearer than ({h_per},{h_gen})");
                            }
                        }
                    }
                }
                // Period: the same class one whole period away.
                let period = hit_of("period");
                assert_eq!(
                    identity(&period),
                    (i64::from(n_per) + if up { 1 } else { -1 }, i64::from(n_gen)),
                    "{label}"
                );
                let moved = period["cents_above_extent_lower"].as_f64().unwrap() - here;
                assert!((moved - if up { 1200.0 } else { -1200.0 }).abs() < 1e-9, "{label}");
            }
        }
    }
}

#[test]
fn a_collection_step_from_a_member_visits_the_adjacent_member_across_tunings() {
    for (label, state) in sweep_states() {
        let members = placed_members(&state);
        let grid = cents_grid(&state);
        // Walk the whole collection upward from the lowest member of period 0.
        let mut here = (0_i32, members[0]);
        let mut seen = 0;
        while seen < members.len() * 2 {
            let reply = step(&state, note(here.0, here.1), true, "collection");
            if reply["ok"] == false {
                break; // a far note without a conventional spelling
            }
            let hit = result(reply);
            let (n_per, n_gen) = identity(&hit);
            assert!(members.contains(&(n_gen as i32)), "{label}");
            assert!(grid[&(n_per as i32, n_gen as i32)] > grid[&here] + 1e-6, "{label}");
            here = (n_per as i32, n_gen as i32);
            seen += 1;
        }
        assert!(seen >= members.len(), "{label}: the walk crossed a whole period");
    }
}

#[test]
fn options_are_complete_consistent_and_every_offered_choice_applies_across_tunings() {
    for (label, state) in sweep_states() {
        let o = options(&state);
        let config = &state["configuration"];
        let members = placed_members(&state);
        // Tonics: one per member, in degree order, exactly one current - the
        // tonic the staff itself names.
        let tonics = o["tonics"].as_array().unwrap();
        assert_eq!(tonics.len(), members.len(), "{label}");
        let mut ids: Vec<&str> = tonics.iter().map(|t| t["id"].as_str().unwrap()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), tonics.len(), "{label}: unique ids");
        let current: Vec<&Value> = tonics.iter().filter(|t| t["current"] == true).collect();
        assert_eq!(current.len(), 1, "{label}");
        let current_index = tonics.iter().position(|t| t["current"] == true).unwrap();
        assert_eq!(
            current_index as u64,
            config["mode_rotation"].as_u64().unwrap() % tonics.len() as u64,
            "{label}"
        );
        if let Ok(tonic) = Some(op("tonic_pitch_label", json!({"state": state}))).filter(|r| r["ok"] == true).ok_or(()) {
            assert_eq!(tonic["result"]["nGen"], current[0]["nGen"], "{label}: the staff names the current tonic");
        }
        let mut sorted: Vec<i64> = tonics.iter().map(|t| t["nGen"].as_i64().unwrap()).collect();
        sorted.sort();
        let mut expected: Vec<i64> = members.iter().map(|m| i64::from(*m)).collect();
        expected.sort();
        assert_eq!(sorted, expected, "{label}: the tonics are the placed members");
        // Every tonic applies, selects that tonic by identity, and changes nothing else.
        for (index, tonic) in tonics.iter().enumerate() {
            let new = applied(&state, tonic["id"].as_str().unwrap());
            assert_eq!(new["configuration"]["mode_rotation"], index, "{label}");
            let mut restored = new.clone();
            restored["configuration"]["mode_rotation"] = config["mode_rotation"].clone();
            assert_eq!(restored, state, "{label}: only the mode changed");
        }
        // Rotations: offered exactly when the rotated collection stays in the
        // vocabulary; the current one is flagged once; each applies.
        let rotations = o["rotations"].as_array().unwrap();
        let mut flagged = 0;
        for rotation in -17..=17_i32 {
            let id = format!("scale:rotation:{rotation}");
            let offered = rotations.iter().find(|r| r["id"] == id.as_str());
            let reply = apply(&state, &id);
            assert_eq!(offered.is_some(), reply["ok"] == true, "{label}: {id} is offered exactly when it applies");
            if let Some(option) = offered {
                assert_eq!(option["members"].as_array().unwrap().len(), members.len(), "{label}");
                if option["current"] == true {
                    flagged += 1;
                    assert_eq!(i64::from(rotation), config["collection_rotation"].as_i64().unwrap());
                }
                let new = result(reply);
                assert_eq!(new["configuration"]["collection_rotation"], rotation, "{label}");
                assert_eq!(new["configuration"]["mode_rotation"], config["mode_rotation"], "{label}");
            }
        }
        assert_eq!(flagged, 1, "{label}: one current rotation");
        // Cycles: the five catalogue scales, each applies.
        let cycles = o["cycles"].as_array().unwrap();
        assert_eq!(cycles.len(), 5, "{label}");
        assert_eq!(cycles.iter().filter(|c| c["current"] == true).count(), 1, "{label}");
        for cycle in cycles {
            let reply = apply(&state, cycle["id"].as_str().unwrap());
            assert_eq!(reply["ok"], true, "{label}: {cycle}");
            assert_eq!(
                result(reply)["configuration"]["scale"] == config["scale"],
                cycle["current"] == true,
                "{label}"
            );
            assert!(cycle["members"].as_array().is_some_and(|m| !m.is_empty()), "{label}: {cycle}");
        }
    }
}

#[test]
fn a_rotation_outside_the_vocabulary_is_not_offered_and_is_refused_by_the_kernel() {
    let s = base();
    let o = options(&s);
    let offered: Vec<i64> = o["rotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().rsplit(':').next().unwrap().parse().unwrap())
        .collect();
    assert!(offered.contains(&0) && offered.contains(&-3));
    assert!(!offered.contains(&17), "17 puts Ti-Do-Re above Tw");
    let reply = apply(&s, "scale:rotation:17");
    refusal(&reply);
    assert_eq!(reply["code"], "theory.note_class.out_of_scope");
}
