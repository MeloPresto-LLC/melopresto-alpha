//! Milestone 5: the change-indicator arrow is a CONNECTOR — a shaft that
//! spans two staff ordinates plus a fixed head — so it cannot be a fixed
//! font glyph like the six `GlyphId`s. It lives in the sibling
//! `ConnectorGlyphId` with the same Kernel-owned analytic construction
//! discipline (`ARCH-004`: geometry computes, never renders).
use melo_staff::glyphs::{ConnectorGlyphId, GlyphId};

#[test]
fn glyph_id_inventory_is_unchanged() {
    assert_eq!(GlyphId::ALL.len(), 6, "the fixed font inventory stays six");
}

#[test]
fn change_arrow_head_is_a_solid_triangle_on_the_design_grid() {
    let head = ConnectorGlyphId::ChangeArrowHead;
    assert_eq!(head.slug(), "change-arrow-head");
    // Owner rulings at the M5 gate (2026-08-16): heavier than the tonic
    // indicator's 10-cent pen, black, a large head, and the head CLOSED —
    // a solid triangle, not an open V.
    assert!(
        head.pen_cents() > 10.0,
        "heavier than the tonic indicator pen"
    );
    assert!(
        head.head_height_cents() >= 100.0,
        "a large head: at least a scale-dot height deep"
    );
    assert!(head.head_half_width_cents() >= 50.0);
    // Analytic predicate: apex and interior are on the head; outside is not.
    assert!(head.contains(500.0, 500.0), "apex is on the head");
    let inside_y = 500.0 + head.head_height_cents() * 0.5;
    assert!(
        head.contains(500.0, inside_y),
        "the head is filled: its interior is on the head"
    );
    assert!(!head.contains(500.0, 900.0), "far below is off");
    assert!(!head.contains(500.0, 100.0), "far above is off");
    let base_y = 500.0 + head.head_height_cents();
    assert!(
        !head.contains(500.0 + head.head_half_width_cents() * 1.2, base_y),
        "outside the base corner is off"
    );
    let y = 500.0 + head.head_height_cents() * 0.9;
    let x_off = head.head_half_width_cents() * 0.5;
    assert!(
        head.contains(500.0 - x_off, y) && head.contains(500.0 + x_off, y),
        "symmetric about the shaft axis"
    );
}
