#![allow(non_snake_case)]
//! Owner-confirmed 2026-09-06: half-P8 defaults, with centres derived from
//! declared ranges when empty and pitch extremes when written (NAM-001).
use melo_staff::*;
mod support;

fn state() -> MeloStaffStateV2 {
    support::state_from_configuration(r#"{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":0,"nGen":0},"upper":{"nPer":0,"nGen":0}},"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"}"#).unwrap()
}

fn bounds(s: &MeloStaffStateV2, notes: &[(i32, i32)]) -> (f64, f64) {
    let melody = MelodyV1 {
        notes: notes
            .iter()
            .map(|&(nPer, nGen)| MelodyNoteV1 { nPer, nGen })
            .collect(),
    };
    let f = s
        .frame_for_melody(&melody, TonicAmbitV1::TonicBounded)
        .unwrap();
    for adjacent in f.segments.windows(2) {
        assert!((adjacent[0].upper_cents - adjacent[1].lower_cents).abs() < 1e-7);
    }
    (
        f.segments.first().unwrap().lower_cents,
        f.segments.last().unwrap().upper_cents,
    )
}

#[test]
fn empty_satb_anchors_and_half_period_minima_survive_tuning_and_key_changes() {
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        for reference in [('G', 0, 3), ('D', 0, 4)] {
            for mode in [0, 5] {
                let mut s = state();
                s.generator_cents = generator;
                s.reference = support::reference(reference);
                s.mode_rotation = mode;
                for (lo, hi, role, centre) in [
                    (60, 79, VocalPartRoleV1::Soprano, (0, 1)),
                    (55, 74, VocalPartRoleV1::Alto, (-1, 2)),
                    (48, 69, VocalPartRoleV1::Tenor, (-2, 3)),
                    (41, 60, VocalPartRoleV1::Bass, (-1, 0)),
                ] {
                    s.extent = s.default_extent_for_vocal_range(lo, hi, role).unwrap();
                    assert_eq!(
                        s.extent.lower, s.extent.upper,
                        "empty state carries a centre anchor, not a written range"
                    );
                    let mut decoded = s.clone();
                    decoded.generator_cents = 700.0;
                    decoded.reference = support::reference(('D', 0, 4));
                    assert_eq!(
                        s.extent.lower,
                        LatticePositionV1 {
                            nPer: centre.0,
                            nGen: centre.1
                        }
                    );
                    assert_eq!(
                        s.extent,
                        decoded
                            .default_extent_for_vocal_range(lo, hi, role)
                            .unwrap(),
                        "creating after retuning must retain the same centre-note identity"
                    );
                    let (lower, upper) = bounds(&s, &[]);
                    // Owner ruling 2026-09-15 (1a): an empty vocal staff is
                    // centred on its own range and expanded outward to the
                    // nearest ratio lines; the tonic bounds it only when the
                    // tonic is the nearest line to that window's lower edge.
                    assert_empty_range_centred(&s, (lower, upper));
                }
            }
        }
    }
}

#[test]
fn empty_satb_voices_are_centred_on_their_own_ranges() {
    // Owner rejection 2026-09-15: four empty SATB staves showing the same
    // Do-to-So portion of the staff, all with Do=C4, are not centred on
    // four different vocal ranges. Each voice's Do must sit where its own
    // range puts it, and the soprano's frame must lie above the bass's.
    let mut s = state();
    let mut do_rows = Vec::new();
    let mut frames = Vec::new();
    for (lo, hi, role) in [
        (60, 79, VocalPartRoleV1::Soprano),
        (55, 74, VocalPartRoleV1::Alto),
        (48, 69, VocalPartRoleV1::Tenor),
        (41, 60, VocalPartRoleV1::Bass),
    ] {
        s.extent = s.default_extent_for_vocal_range(lo, hi, role).unwrap();
        let (lower, upper) = bounds(&s, &[]);
        let do_cents = s.do_cents_above_extent_lower().unwrap();
        // The range centre itself is inside the frame.
        assert!(lower <= 1e-7 && upper >= -1e-7, "{role:?}: frame {lower}..{upper} must hold its range centre");
        // Do's offset above the lower edge, and the frame, in the lattice
        // frame of reference (cents above the centre anchor).
        do_rows.push(((do_cents - lower) % s.period_cents + s.period_cents) % s.period_cents);
        // The extent anchor's absolute position, as cents relative to Re0.
        let anchor = -s.note_cents_above_extent_lower(0, 0).unwrap();
        frames.push((anchor, lower, upper));
    }
    assert!(
        do_rows[0] != do_rows[3] || do_rows[1] != do_rows[2],
        "four ranges cannot all put Do at the same offset: {do_rows:?}"
    );
    // Soprano above alto above tenor above bass, in absolute lattice cents.
    for pair in frames.windows(2) {
        let (anchor_a, lower_a, _) = pair[0];
        let (anchor_b, lower_b, _) = pair[1];
        assert!(anchor_a + lower_a > anchor_b + lower_b, "voices must descend: {frames:?}");
    }
}

#[test]
fn written_extremes_define_the_minimum_before_ratio_enclosure() {
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        for notes in [
            vec![(0, 0)],
            vec![(0, 0), (-1, 2)],
            vec![(0, 0), (0, 1)],
            vec![(-1, 1), (2, 0)],
            vec![(0, 0), (-1, 2), (-1, 2), (-1, 2)],
        ] {
            let mut s = state();
            s.generator_cents = generator;
            let positions: Vec<_> = notes
                .iter()
                .map(|&(nPer, nGen)| LatticePositionV1 { nPer, nGen })
                .collect();
            s.extent = s.fit_extent_to_notes(&positions).unwrap().unwrap();
            let projected: Vec<_> = notes
                .iter()
                .map(|&(p, g)| f64::from(p) * s.period_cents + f64::from(g) * generator)
                .collect();
            let lo = projected.iter().copied().reduce(f64::min).unwrap();
            let hi = projected.iter().copied().reduce(f64::max).unwrap();
            let origin = f64::from(s.extent.lower.nPer) * s.period_cents
                + f64::from(s.extent.lower.nGen) * generator;
            let (lower, upper) = bounds(&s, &notes);
            let centre = (lo + hi) / 2.0 - origin;
            let half = (hi - lo).max(s.period_cents / 2.0) / 2.0;
            assert_ratio_enclosure(&s, (lower, upper), (centre - half, centre + half));
        }
    }
}

#[test]
fn modal_band_label_names_the_visible_tonic_with_a_non_do_origin() {
    let mut s = state();
    s.mode_rotation = 5;
    s.extent.upper = LatticePositionV1 { nPer: 0, nGen: 1 };
    let melody = MelodyV1 {
        notes: vec![
            MelodyNoteV1 { nPer: 0, nGen: 0 },
            MelodyNoteV1 { nPer: 0, nGen: 1 },
        ],
    };
    let banded = s
        .frame_for_melody_banded(
            &melody,
            TonicAmbitV1::TonicBounded,
            FrameOptionsV1::default(),
        )
        .unwrap();
    let band = &banded.bands[0];
    let row = s
        .note_cents_above_extent_lower(band.tonic_label.nPer, band.tonic_label.nGen)
        .unwrap();
    assert!((row - 700.0).abs() < 1e-7);
    assert!(row >= band.lower_cents && row <= band.upper_cents);
    assert!(
        (row - s.tonic_cents_above_extent_lower().unwrap()
            - f64::from(band.label_period_index) * s.period_cents)
            .abs()
            < 1e-7
    );
}

#[test]
fn generic_catalogue_centres_keep_exact_identity_for_every_reference_form() {
    for generator in [686.0, 700.0, 720.0] {
        for reference in [
            support::reference(('D', 0, 4)),
            support::reference(('F', 0, 3)),
            support::relative(generator, -4, 7),
            support::reference(('G', 0, 4)),
        ] {
            for mode in 0..7 {
                let mut s = state();
                s.generator_cents = generator;
                s.reference = reference;
                s.mode_rotation = mode;
                for (lo, hi, centre) in [(21, 108, (-1, 2)), (48, 72, (1, -2)), (62, 62, (0, 0))] {
                    s.extent = s.default_extent_for_instrument_range(Some((lo, hi))).unwrap();
                    assert_eq!(
                        s.extent.lower,
                        LatticePositionV1 {
                            nPer: centre.0,
                            nGen: centre.1
                        }
                    );
                    assert_eq!(s.extent.lower, s.extent.upper);
                    if s.extent.lower == (LatticePositionV1 { nPer: 0, nGen: 0 }) {
                        // The Re0 sentinel: no range to centre on.
                        assert_empty_tonic_bounds(&s, bounds(&s, &[]));
                    } else {
                        assert_empty_range_centred(&s, bounds(&s, &[]));
                    }
                    assert_eq!(
                        s.reference, reference,
                        "catalogue decoding cannot rebind Re0"
                    );
                }
            }
        }
    }
    assert!(state().default_extent_for_instrument_range(Some((70, 60))).is_err());
    // Key numbers have no lower or upper limit (`KERN-022`).
    for (lo, hi) in [(-1, 60), (60, 128)] {
        assert!(state().default_extent_for_instrument_range(Some((lo, hi))).is_ok());
    }
}

#[test]
fn reference_changes_only_sounding_projection_and_tonic_text() {
    let mut s = state();
    s.generator_cents = 696.0;
    s.extent = s
        .default_extent_for_vocal_range(60, 79, VocalPartRoleV1::Soprano)
        .unwrap();
    let empty = MelodyV1 { notes: vec![] };
    let frame = s
        .frame_for_melody(&empty, TonicAmbitV1::TonicBounded)
        .unwrap();
    let model = s.render_model().unwrap();
    let initial = s.note_sounding_pitch(0, 1, &dt_tuning::Dtf0JiMap::default()).unwrap();
    let label = s.tonic_pitch_label().unwrap();
    for reference in [
        support::reference(('G', 0, 3)),
        support::reference(('A', 0, 3)),
    ] {
        let mut changed = s.clone();
        changed.reference = reference;
        assert_eq!(
            changed
                .frame_for_melody(&empty, TonicAmbitV1::TonicBounded)
                .unwrap(),
            frame
        );
        assert_eq!(changed.render_model().unwrap(), model);
        let projected = changed.note_sounding_pitch(0, 1, &dt_tuning::Dtf0JiMap::default()).unwrap();
        assert_ne!(projected.frequency_hz, initial.frequency_hz);
        assert!(
            (projected.frequency_hz / changed.reference_frequency_hz()
                - 2_f64.powf(696.0 / 1200.0))
            .abs()
                < 1e-10
        );
        assert_ne!(changed.tonic_pitch_label().unwrap().label, label.label);
    }
}

#[test]
fn authored_key_changes_use_current_lattice_widths() {
    for generator in [4800.0 / 7.0, 696.0, 700.0, 710.0, 720.0] {
        let mut initial = state(); initial.generator_cents = generator;
        for (p, g) in [(0,1), (-1,3), (0,12)] {
            let mut next = initial.clone(); next.reference = support::relative(generator,p,g);
            let expected = initial.reference_frequency_hz() * 2_f64.powf((f64::from(p)*1200.0+f64::from(g)*generator)/1200.0);
            assert!((next.reference_frequency_hz()-expected).abs()<1e-8);
            assert_eq!(next.extent, initial.extent);
            let delta = initial.change_indicator(&next).unwrap().key_change.unwrap().delta;
            assert_eq!((delta.n_per,delta.n_gen),(p,g));
        }
    }
}

#[test]
fn every_relative_vector_preserves_its_identity_through_current_tuning() {
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        let mut s = state();
        s.generator_cents = generator;
        for n_per in -1..=1 {
            for n_gen in -15..=19 {
                let mut changed = s.clone();
                changed.reference = support::relative(generator, n_per, n_gen);
                let indicator = s.change_indicator(&changed).unwrap();
                if n_per == 0 && n_gen == 0 { assert!(indicator.key_change.is_none()); }
                else {
                    let delta = indicator.key_change.unwrap().delta;
                    assert_eq!((delta.n_per, delta.n_gen), (n_per, n_gen), "{generator}");
                }
            }
        }
    }
}

#[test]
fn tonic_external_pitch_label_matches_its_re0_derived_sounding_projection() {
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        for mode in 0..7 {
            let mut s = state();
            s.generator_cents = generator;
            s.mode_rotation = mode;
            let tonic = s.tonic_pitch_label().unwrap();
            let sounding = s.note_sounding_pitch(tonic.nPer, tonic.nGen, &dt_tuning::Dtf0JiMap::default()).unwrap();
            assert_eq!(
                tonic.key_number, sounding.key_number,
                "{generator} mode{mode}: external MIDI pitch must derive from Re0/current tuning"
            );
            assert_eq!(
                (tonic.step, tonic.alter, tonic.octave),
                (sounding.step, sounding.alter, sounding.octave)
            );
        }
    }
}

#[test]
fn unspecified_instrument_range_uses_re0_instead_of_stale_written_bounds() {
    let mut s = state();
    s.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: 2, nGen: 0 },
        upper: LatticePositionV1 { nPer: 4, nGen: 0 },
    };
    for generator in [686.0, 700.0, 720.0] {
        s.generator_cents = generator;
        s.reference = support::reference(('G', 0, 3));
        let anchor = s.default_extent_for_instrument_range(None).unwrap();
        assert_eq!(
            anchor,
            StaffExtentV1 {
                lower: LatticePositionV1 { nPer: 0, nGen: 0 },
                upper: LatticePositionV1 { nPer: 0, nGen: 0 }
            }
        );
        s.extent = anchor;
        assert_empty_tonic_bounds(&s, bounds(&s, &[]));
    }
}

#[test]
fn frame_labels_can_cross_the_midi_boundary_while_written_notes_remain_playable() {
    for (pitch, reference_key, mode, label_key) in [(('C', 0, -1), 0, 0, -2), (('G', 0, 9), 127, 2, 129)] {
        let mut s = state();
        s.reference = support::reference(pitch);
        s.mode_rotation = mode;
        assert_eq!(s.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, reference_key);
        let melody = MelodyV1 {
            notes: vec![MelodyNoteV1 { nPer: 0, nGen: 0 }],
        };
        let frame = s
            .frame_for_melody_banded(
                &melody,
                TonicAmbitV1::TonicBounded,
                FrameOptionsV1::default(),
            )
            .unwrap();
        let label = &frame.bands[0].tonic_label;
        assert_eq!(label.key_number, label_key);
        assert_eq!(
            s.note_sounding_pitch(label.nPer, label.nGen, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number,
            label_key,
            "the label and the sounding pitch state one key number, with no limit"
        );
    }
}

#[test]
fn high_playable_note_frame_uses_the_exact_tonic_register_without_search_limits() {
    let mut s = state();
    let note = LatticePositionV1 { nPer: 5, nGen: 0 };
    s.extent = StaffExtentV1 {
        lower: note,
        upper: note,
    };
    assert_eq!(
        s.note_sounding_pitch(note.nPer, note.nGen, &dt_tuning::Dtf0JiMap::default())
            .unwrap()
            .key_number,
        122
    );
    let melody = MelodyV1 {
        notes: vec![MelodyNoteV1 {
            nPer: note.nPer,
            nGen: note.nGen,
        }],
    };
    let frame = s
        .frame_for_melody_banded(
            &melody,
            TonicAmbitV1::TonicBounded,
            FrameOptionsV1::default(),
        )
        .unwrap();
    let label = &frame.bands[0].tonic_label;
    assert_eq!((label.nPer, label.nGen, label.key_number), (6, -2, 120));
}

// Owner correction 2026-09-08: the half-period is a minimum; finish each
// outer edge on the nearest currently visible ratio-line (NAM-001).
fn assert_ratio_enclosure(s: &MeloStaffStateV2, actual: (f64, f64), minimum: (f64, f64)) {
    assert_ratio_enclosure_within(s, actual, minimum, 1e-7);
}

/// The frame encloses `minimum` except that either edge may sit up to `tol`
/// cents inside it when a visible ratio line lies there (the empty-default
/// tempering snap, EMPTY_EDGE_SNAP_CENTS_V1), and each edge is the nearest
/// visible ratio line outward of the snapped window.
fn assert_ratio_enclosure_within(
    s: &MeloStaffStateV2,
    actual: (f64, f64),
    minimum: (f64, f64),
    tol: f64,
) {
    let origin = s.do_cents_above_extent_lower().unwrap();
    let mut lines = vec![0.0];
    lines.extend(
        s.ji_lines()
            .unwrap()
            .into_iter()
            .filter(|l| l.visible)
            .map(|l| l.cents),
    );
    let first = ((minimum.0 - origin) / s.period_cents).floor() as i32 - 1;
    let last = ((minimum.1 - origin) / s.period_cents).ceil() as i32 + 1;
    let candidates: Vec<f64> = (first..=last)
        .flat_map(|p| {
            lines
                .iter()
                .map(move |c| origin + f64::from(p) * s.period_cents + c)
        })
        .collect();
    assert!(
        actual.0 <= minimum.0 + tol && actual.1 >= minimum.1 - tol,
        "frame {actual:?} must enclose {minimum:?} within {tol} cents"
    );
    for edge in [actual.0, actual.1] {
        assert!(
            candidates.iter().any(|c| (c - edge).abs() < 1e-7),
            "edge {edge} must be a visible ratio-line at generator {}",
            s.generator_cents
        );
    }
    assert!(
        !candidates
            .iter()
            .any(|c| *c > actual.0 + 1e-7 && *c <= minimum.0 + tol),
        "lower edge must be nearest outward line"
    );
    assert!(
        !candidates
            .iter()
            .any(|c| *c < actual.1 - 1e-7 && *c >= minimum.1 - tol),
        "upper edge must be nearest outward line"
    );
}

#[test]
fn automatic_ratio_edges_cover_all_fourteen_cases_through_tuning_sweep() {
    for step in 0..=68 {
        for mode in 0..7 {
            for bounded in [false, true] {
                let mut s = state();
                s.mode_rotation = mode;
                let tonic = s.tonic_pitch_label().unwrap().key_number;
                let (lo, hi) = if bounded {
                    (tonic, tonic + 6)
                } else {
                    (tonic - 3, tonic + 3)
                };
                s.extent = s.default_extent_for_instrument_range(Some((lo, hi))).unwrap();
                s.generator_cents = 686.0 + f64::from(step) / 2.0;
                let before = s.clone();
                let ambit = if bounded {
                    TonicAmbitV1::TonicBounded
                } else {
                    TonicAmbitV1::TonicCentered
                };
                let empty = MelodyV1 { notes: vec![] };
                let frame = s.frame_for_melody(&empty, ambit).unwrap();
                let actual = (
                    frame.segments.first().unwrap().lower_cents,
                    frame.segments.last().unwrap().upper_cents,
                );
                assert_empty_range_centred(&s, actual);
                if bounded && (s.generator_cents - 700.0).abs() < 1e-9 {
                    // The accepted 2026-09-08 picture: at a 700-cent
                    // generator a range sitting on its tonic starts there.
                    assert_empty_tonic_bounds(&s, actual);
                }
                assert_eq!(s, before, "frame derivation cannot alter saved state");
                let banded = s
                    .frame_for_melody_banded(&empty, ambit, FrameOptionsV1::default())
                    .unwrap();
                assert_eq!(banded.bands[0].lower_cents, actual.0);
                assert_eq!(banded.bands[0].upper_cents, actual.1);
            }
        }
    }
}

#[test]
fn empty_tonic_bounded_frames_start_on_the_tonic_ratio() {
    // Do, Re, Mi, Fa, So, La, Ti in the canonical mode order.
    let ratios: [(f64, f64); 7] = [
        (1.0, 1.0),
        (9.0, 8.0),
        (5.0, 4.0),
        (4.0, 3.0),
        (3.0, 2.0),
        (5.0, 3.0),
        (15.0, 8.0),
    ];
    for (mode, (n, d)) in ratios.into_iter().enumerate() {
        let mut s = state();
        s.mode_rotation = mode as u32;
        let tonic = s.tonic_pitch_label().unwrap().key_number;
        s.extent = s
            .default_extent_for_instrument_range(Some((tonic, tonic + 6)))
            .unwrap();
        for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
            s.generator_cents = generator;
            let before = s.clone();
            let (lower, upper) = bounds(&s, &[]);
            assert_empty_range_centred(&s, (lower, upper));
            let origin = s.do_cents_above_extent_lower().unwrap();
            let relative = (lower - origin).rem_euclid(1200.0);
            let expected = 1200.0 * (n / d).log2();
            let starts_on_tonic = (relative - expected).abs() < 1e-7
                || (relative - expected - 1200.0).abs() < 1e-7;
            // Owner 2026-09-08: a range that sits on its tonic starts on the
            // tonic's ratio line at a 700-cent generator, where the tempered
            // tonic is within the snap of that line. Far from 700 the range
            // centre, not the tonic, decides (owner 2026-09-15, 1a).
            if (generator - 700.0).abs() < 1e-9 {
                assert!(starts_on_tonic,
                    "mode {mode}, generator {generator}: bottom must be tonic ratio {n}/{d}, got {relative}");
            }
            if !starts_on_tonic {
                assert_eq!(s, before);
                continue;
            }
            // The upper edge may snap down onto a ratio line within the
            // tempering tolerance of the half-period minimum.
            assert!(upper - lower >= 600.0 - EMPTY_EDGE_SNAP_CENTS_V1 - 1e-7);
            let frame = s
                .frame_for_melody_banded(
                    &MelodyV1 { notes: vec![] },
                    TonicAmbitV1::TonicBounded,
                    FrameOptionsV1::default(),
                )
                .unwrap();
            let label = &frame.bands[0].tonic_label;
            let labelled_cents = s
                .note_cents_above_extent_lower(label.nPer, label.nGen)
                .unwrap();
            assert!(
                (labelled_cents - lower).abs() < 120.0,
                "boundary tonic must not be labelled in the next octave"
            );
            assert_eq!(s, before);
        }
    }
}

#[test]
fn an_empty_vocal_staff_is_range_centred_and_only_a_tonic_shaped_range_starts_on_its_tonic() {
    // A Do-mode soprano (range C4..G5, centre A4): the window's lower edge
    // sits near Fa, far from any Do row, so the frame is range-centred and
    // ratio-expanded; its Do row is inside the frame or on an edge, never
    // below it.
    let mut s = state();
    s.extent = s
        .default_extent_for_vocal_range(60, 79, VocalPartRoleV1::Soprano)
        .unwrap();
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        s.generator_cents = generator;
        let (lower, upper) = bounds(&s, &[]);
        assert_empty_range_centred(&s, (lower, upper));
        let do_cents = s.do_cents_above_extent_lower().unwrap();
        let do_row = do_cents + ((lower - do_cents - 1e-7) / 1200.0).ceil() * 1200.0;
        assert!(
            do_row >= lower - 1e-7 && do_row <= upper + 1e-7,
            "generator {generator}: a Do row {do_row} must lie within {lower}..{upper}"
        );
        assert!(
            (lower - do_cents).rem_euclid(1200.0) > 1e-7 || (generator - 700.0).abs() > 1e-9,
            "the soprano's frame must not start on Do at 700 cents: {lower}"
        );
    }
    // The fixture shape (range tonic..tonic+6) starts on its tonic at a
    // 700-cent generator, where the tempered tonic is within the snap of
    // its ratio line (owner 2026-09-08).
    let mut s = state();
    let tonic = s.tonic_pitch_label().unwrap().key_number;
    s.extent = s
        .default_extent_for_instrument_range(Some((tonic, tonic + 6)))
        .unwrap();
    assert_empty_tonic_bounds(&s, bounds(&s, &[]));
    // With no declared range at all (the Re0 sentinel) the staff always
    // starts on its tonic row, at every generator.
    let mut s = state();
    s.extent = s.default_extent_for_instrument_range(None).unwrap();
    for generator in [686.0, 696.0, 700.0, 710.0, 720.0] {
        s.generator_cents = generator;
        assert_empty_tonic_bounds(&s, bounds(&s, &[]));
    }
}

/// An empty default centred on its declared range: half a period on the
/// centre, expanded outward to the nearest ratio lines with the tempering
/// snap (owner 2026-09-15, option 1a).
fn assert_empty_range_centred(s: &MeloStaffStateV2, actual: (f64, f64)) {
    assert_ratio_enclosure_within(
        s,
        actual,
        (-s.period_cents / 4.0, s.period_cents / 4.0),
        EMPTY_EDGE_SNAP_CENTS_V1,
    );
}

fn assert_empty_tonic_bounds(s: &MeloStaffStateV2, actual: (f64, f64)) {
    let ratios: [(f64, f64); 7] = [
        (1.0, 1.0),
        (9.0, 8.0),
        (5.0, 4.0),
        (4.0, 3.0),
        (3.0, 2.0),
        (5.0, 3.0),
        (15.0, 8.0),
    ];
    let (n, d) = ratios[s.mode_rotation as usize];
    let origin = s.do_cents_above_extent_lower().unwrap() + 1200.0 * (n / d).log2();
    let expected = origin + ((-300.0 - origin) / 1200.0).round() * 1200.0;
    assert!(
        (actual.0 - expected).abs() < 1e-7,
        "tonic lower edge {actual:?}, expected {expected}"
    );
    assert_ratio_enclosure_within(
        s,
        actual,
        (expected, expected + 600.0),
        EMPTY_EDGE_SNAP_CENTS_V1,
    );
}
