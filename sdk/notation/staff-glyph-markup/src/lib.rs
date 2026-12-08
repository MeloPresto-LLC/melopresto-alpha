// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! SVG drawing markup for the MeloPresto Staff glyphs.
//!
//! The Kernel states each glyph's outline, fill and pen width as numbers
//! (`melo_api::melo_staff_glyph_rendering_v1_json`). This crate writes one
//! SVG `path` element for a glyph from those numbers and restates no shape
//! (`KERN-015`).

use serde_json::Value;

fn number(value: &Value, name: &str) -> Result<f64, String> {
    value[name].as_f64().ok_or_else(|| format!("glyph outline has no number {name}"))
}

/// The `d` attribute of a closed polygon: `M x y L x y ... Z`.
fn polygon_path(points: &[Value]) -> Result<String, String> {
    let mut d = String::new();
    for (index, point) in points.iter().enumerate() {
        let x = point[0].as_f64().ok_or("glyph outline point has no x")?;
        let y = point[1].as_f64().ok_or("glyph outline point has no y")?;
        d.push_str(if index == 0 { "M " } else { "L " });
        d.push_str(&format!("{x:.1} {y:.1} "));
    }
    d.push('Z');
    Ok(d)
}

/// One glyph's SVG `path` element, in design units, from one entry of the
/// Kernel's `glyphs` list.
pub fn glyph_markup(glyph: &Value) -> Result<String, String> {
    let outline = &glyph["outline"];
    let d = match outline["kind"].as_str() {
        Some("polygon") => polygon_path(outline["points"].as_array().ok_or("polygon outline has no points")?)?,
        // The outer left half-ellipse down (sweep 0) and the inner left
        // half-circle back up (sweep 1), closed.
        Some("crescent") => {
            let tip = number(outline, "tip_x")?;
            let top = number(outline, "top_y")?;
            let bottom = number(outline, "bottom_y")?;
            let rx = number(outline, "outer_rx")?;
            let ry = number(outline, "ry")?;
            format!("M {tip:.1} {top:.1} A {rx:.1} {ry:.1} 0 0 0 {tip:.1} {bottom:.1} A {ry:.1} {ry:.1} 0 0 1 {tip:.1} {top:.1} Z")
        }
        other => return Err(format!("unknown glyph outline {other:?}")),
    };
    let fill = glyph["fill"].as_str().ok_or("glyph has no fill")?;
    let stroke_width = number(glyph, "stroke_width")?;
    let stroke = if stroke_width > 0.0 {
        format!(" stroke=\"black\" stroke-width=\"{stroke_width:.1}\"")
    } else {
        String::new()
    };
    Ok(format!("<path fill=\"{fill}\"{stroke} d=\"{d}\"/>"))
}

/// The Kernel's glyph rendering reply with each glyph's `markup` added.
pub fn glyph_rendering_with_markup_json() -> Result<String, String> {
    let mut rendering: Value = serde_json::from_str(&melo_api::melo_staff_glyph_rendering_v1_json()?)
        .map_err(|error| error.to_string())?;
    for glyph in rendering["glyphs"].as_array_mut().ok_or("glyph rendering has no glyphs")? {
        let markup = glyph_markup(glyph)?;
        glyph["markup"] = Value::from(markup);
    }
    serde_json::to_string(&rendering).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_filled_polygon_has_no_stroke_and_a_stroked_outline_has_its_pen() {
        let notehead = json!({"outline": {"kind": "polygon", "points": [[0.0, 0.0], [10.0, 0.0], [5.0, 8.66]]}, "fill": "black", "stroke_width": 0.0});
        assert_eq!(glyph_markup(&notehead).unwrap(), r#"<path fill="black" d="M 0.0 0.0 L 10.0 0.0 L 5.0 8.7 Z"/>"#);
        let ring = json!({"outline": {"kind": "polygon", "points": [[1.0, 2.0]]}, "fill": "none", "stroke_width": 40.0});
        assert_eq!(glyph_markup(&ring).unwrap(), r#"<path fill="none" stroke="black" stroke-width="40.0" d="M 1.0 2.0 Z"/>"#);
    }

    #[test]
    fn every_kernel_glyph_has_markup() {
        let rendering: Value = serde_json::from_str(&glyph_rendering_with_markup_json().unwrap()).unwrap();
        let glyphs = rendering["glyphs"].as_array().unwrap();
        assert_eq!(glyphs.len(), 6);
        assert!(glyphs.iter().all(|glyph| glyph["markup"].as_str().unwrap().starts_with("<path fill=")));
    }
}
