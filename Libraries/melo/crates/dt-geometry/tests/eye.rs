// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
use dt_geometry::{disk_overlaps_polygon, tangent_eye_contour, Vec2};
#[test]
fn contour_has_circle_sides_tangent_flats_and_rounded_tips() {
    let points = tangent_eye_contour(0.29, 0.645 / 0.5, 0.29 / 3.0, 32).unwrap();
    assert!(points.len() > 100);
    let max_x = points.iter().map(|p| p.x).fold(0.0, f64::max);
    let max_y = points.iter().map(|p| p.y).fold(0.0, f64::max);
    assert!((max_x - 0.29).abs() < 1e-12);
    assert!(max_y > 0.33 && max_y < 0.35);
    assert!(disk_overlaps_polygon(Vec2::ZERO, 0.01, &points));
    assert!(!disk_overlaps_polygon(Vec2::new(0.79, 0.0), 0.5, &points));
}
