//! Editing-adjacent facts the Kernel keeps: the current-key label and the
//! relative key change. Keyboard stepping, the change panel's option list and
//! applying a panel choice are MeloPresto Score behaviour (`KERN-012`) and are
//! tested in the Score bridge crate (`melo-musescore-bridge/tests/editing_contract.rs`).
use melo_staff::*;
mod support;

fn base() -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        collection_rotation: 0,
        mode_rotation: 0,
        generator_cents: 700.0,
        period_cents: PERIOD_CENTS_V1,
        embedding: MosEmbeddingV1 {
            large_steps: 5,
            small_steps: 2,
        },
        extent: StaffExtentV1 {
            lower: LatticePositionV1 { nPer: 1, nGen: -2 },
            upper: LatticePositionV1 { nPer: 2, nGen: -2 },
        },
        tonic_ambit: Some(TonicAmbitV1::TonicBounded),
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

#[test]
fn relative_key_changes_preserve_the_authored_interval() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let mut initial = base();
        initial.generator_cents = generator;
        for (p, g) in [(0, 1), (-1, 1), (-1, 3)] {
            let mut next = initial.clone();
            next.reference = support::relative(generator, p, g);
            let delta = initial.change_indicator(&next).unwrap().key_change.unwrap().delta;
            assert_eq!((delta.n_per, delta.n_gen), (p,g));
            let expected = initial.reference_frequency_hz() * 2_f64.powf((f64::from(p)*1200.0+f64::from(g)*generator)/1200.0);
            assert!((next.reference_frequency_hz()-expected).abs()<1e-9);
            assert_eq!(next.extent, initial.extent);
            let mut both = next.clone();
            both.mode_rotation = 5; // La mode, the tonic mode:1 selects
            assert_eq!(both.reference, next.reference);
            assert_eq!(initial.change_indicator(&both).unwrap().kinds, vec![ChangeKind::Key, ChangeKind::Mode]);
        }
    }
}

// Owner spec 2026-08-17: the staff shows its current key as "[PitchN]:" left
// of the tonic indicator — the tonic's sounding pitch name (spelled from the
// lattice relative to the pinned Re0) and MIDI octave (C4 = 60). Unpinned
// staves use the Kernel default (Re0 = 62); the label always exists.
#[test]
fn tonic_pitch_label_names_the_sounding_tonic() {
    let base = r#"{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"}"#;
    let st: MeloStaffStateV2 = support::state_from_configuration(base).unwrap();
    let l = st.tonic_pitch_label().unwrap();
    assert_eq!(l.label, "C4", "Do-mode, default Re0 = 62: tonic Do4 = C4");
    assert_eq!(l.key_number, 60);
    assert_eq!(l.anchor, FallbackAnchorV1::ExplicitReference);
    // La-mode: the tonic La sits above Do4 -> A4 = 69.
    let mut la = st.clone();
    la.mode_rotation = 5;
    let l = la.tonic_pitch_label().unwrap();
    assert_eq!(l.label, "A4");
    assert_eq!(l.key_number, 69);
    // Pinned Re0 = 53 (F3): Do-mode tonic is E♭3 = 51 — spelled from the
    // lattice (Re0 = F, Do two fifths below = E♭), never D♯.
    let mut pinned = st.clone();
    pinned.reference = support::reference(('F', 0, 3));
    let l = pinned.tonic_pitch_label().unwrap();
    assert_eq!(l.label, "E♭3");
    assert_eq!(l.key_number, 51);
    assert_eq!(l.anchor, FallbackAnchorV1::ExplicitReference);
    // Pinned Re0 = 66 (F#4): Do-mode tonic is E4 = 64.
    pinned.reference = support::reference(('F', 1, 4));
    assert_eq!(pinned.tonic_pitch_label().unwrap().label, "E4");
    // The Parallel Minor Notes (collection rotation -3) keep the tonic on Do: still C4.
    let mut parallel_minor = st.clone();
    parallel_minor.collection_rotation = -3;
    assert_eq!(parallel_minor.tonic_pitch_label().unwrap().label, "C4");
}

#[test]
fn tonic_pitch_labels_use_musical_symbols_for_every_accidental() {
    let mut seen = [false; 5];
    for collection_rotation in -17..=17 {
        for mode_rotation in 0..7 {
            for pitch in [('C', 0, 3), ('C', 1, 3), ('D', -1, 3), ('D', 0, 3), ('E', -1, 3), ('E', 0, 3), ('F', 0, 3), ('F', 1, 3), ('G', -1, 3), ('G', 0, 3), ('A', -1, 3), ('A', 0, 3), ('B', -1, 3), ('B', 0, 3), ('C', 0, 4), ('D', 0, 4), ('E', 0, 4), ('F', 0, 4), ('G', 0, 4), ('A', 0, 4), ('B', 0, 4)] {
                let mut state = base();
                state.collection_rotation = collection_rotation;
                state.mode_rotation = mode_rotation;
                state.reference = support::reference(pitch);
                let Ok(label) = state.tonic_pitch_label() else {
                    continue;
                };
                let symbol = match label.alter {
                    -2 => "𝄫",
                    -1 => "♭",
                    0 => "",
                    1 => "♯",
                    2 => "𝄪",
                    _ => continue,
                };
                assert_eq!(
                    label.label,
                    format!("{}{}{}", label.step, symbol, label.octave),
                    "alter {} must use its musical symbol",
                    label.alter
                );
                seen[(label.alter + 2) as usize] = true;
            }
        }
    }
    assert!(
        seen.into_iter().all(|value| value),
        "all five spellings exercised"
    );
}
