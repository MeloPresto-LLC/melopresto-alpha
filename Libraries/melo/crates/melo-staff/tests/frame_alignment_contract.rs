use melo_staff::*;
mod support;

fn state(lower: LatticePositionV1) -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .map(str::to_owned)
            .to_vec(),
        collection_rotation: 0,
        mode_rotation: 0,
        generator_cents: 700.0,
        period_cents: 1200.0,
        embedding: MosEmbeddingV1 {
            large_steps: 5,
            small_steps: 2,
        },
        extent: StaffExtentV1 {
            lower,
            upper: LatticePositionV1 {
                nPer: lower.nPer + 1,
                nGen: lower.nGen,
            },
        },
        tonic_ambit: None,
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

#[test]
fn different_extent_origins_share_one_anchored_do_line() {
    let a = state(LatticePositionV1 { nPer: 1, nGen: -2 });
    let mut b = state(LatticePositionV1 { nPer: 0, nGen: -1 });
    b.reference = support::reference(('C', 0, 5));
    let sections = vec![
        FrameAlignmentSectionV1 {
            state: a.clone(),
            segments: vec![StaveSegmentV1 {
                lower_cents: 0.0,
                upper_cents: 1400.0,
                whole: false,
            }],
        },
        FrameAlignmentSectionV1 {
            state: b.clone(),
            segments: vec![StaveSegmentV1 {
                lower_cents: 0.0,
                upper_cents: 1000.0,
                whole: false,
            }],
        },
    ];
    let left = a.align_section_frames(&sections, false).unwrap();
    let right = b.align_section_frames(&sections, false).unwrap();
    let do_left = a.note_cents_above_extent_lower(1, -2).unwrap();
    let do_right = b.note_cents_above_extent_lower(1, -2).unwrap();
    // One anchored Do-line: both callers describe the same rows relative to
    // their own Do0, exactly (owner ruling 2026-09-12: never shifted by a period).
    assert_eq!(
        left.bands.last().unwrap().upper_cents - do_left,
        right.bands.last().unwrap().upper_cents - do_right
    );
    assert_eq!(
        left.bands.first().unwrap().lower_cents - do_left,
        right.bands.first().unwrap().lower_cents - do_right
    );
    assert_eq!(
        a.reference,
        support::reference(('D', 0, 4))
    );
    assert_eq!(
        b.reference,
        support::reference(('C', 0, 5))
    );
}

#[test]
fn shared_elision_keeps_a_period_used_by_any_section() {
    let a = state(LatticePositionV1 { nPer: 1, nGen: -2 });
    let segment = |lower_cents, upper_cents| StaveSegmentV1 {
        lower_cents,
        upper_cents,
        whole: true,
    };
    let mut sections = vec![FrameAlignmentSectionV1 {
        state: a.clone(),
        segments: vec![segment(0.0, 1200.0), segment(3600.0, 4800.0)],
    }];
    let gap = a.align_section_frames(&sections, true).unwrap();
    assert_eq!(gap.bands.len(), 2);
    assert_eq!(gap.omitted_period_count, 2);
    sections.push(FrameAlignmentSectionV1 {
        state: a.clone(),
        segments: vec![segment(1200.0, 2400.0)],
    });
    let shared = a.align_section_frames(&sections, true).unwrap();
    assert_eq!(shared.bands.len(), 2);
    assert_eq!(shared.omitted_period_count, 1);
    assert_eq!(shared.bands[0].upper_cents, 2400.0);
    assert!(a.align_section_frames(&[], false).is_err());
}

#[test]
fn a_section_is_never_moved_by_a_period_to_shorten_the_union() {
    // Owner ruling 2026-09-12: the pitch on the Do row after a key change is
    // fixed by the key change; the union may be tall, never wrong.
    let a = state(LatticePositionV1 { nPer: 1, nGen: -2 });
    let mut b = state(LatticePositionV1 { nPer: 1, nGen: -2 });
    b.reference = support::reference(('G', 0, 4));
    let do_a = a.note_cents_above_extent_lower(1, -2).unwrap();
    let do_b = b.note_cents_above_extent_lower(1, -2).unwrap();
    let sections = vec![
        FrameAlignmentSectionV1 {
            state: a.clone(),
            segments: vec![StaveSegmentV1 {
                lower_cents: do_a,
                upper_cents: do_a + 1200.0,
                whole: true,
            }],
        },
        FrameAlignmentSectionV1 {
            state: b.clone(),
            segments: vec![StaveSegmentV1 {
                lower_cents: do_b + 1100.0,
                upper_cents: do_b + 1900.0,
                whole: false,
            }],
        },
    ];
    let as_a = a.align_section_frames(&sections, false).unwrap();
    let as_b = b.align_section_frames(&sections, false).unwrap();
    let height = |frame: &AlignedFrameV1| {
        frame.bands.last().unwrap().upper_cents - frame.bands.first().unwrap().lower_cents
    };
    assert!((height(&as_a) - 1900.0).abs() < 1e-6, "{}", height(&as_a));
    assert!((height(&as_b) - 1900.0).abs() < 1e-6, "{}", height(&as_b));
    assert!((as_b.bands.first().unwrap().lower_cents - do_b).abs() < 1e-6);
    assert!((as_b.bands.last().unwrap().upper_cents - (do_b + 1900.0)).abs() < 1e-6);
}
