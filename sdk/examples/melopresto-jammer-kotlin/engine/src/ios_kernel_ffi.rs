// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Small C boundary for iOS callers of the canonical Kernel geometry.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

pub struct MeloIosPreparedHits {
    geometry: melo_api::WhobawiPreparedHits,
    result: Vec<i32>,
}

fn into_c_string(result: Result<String, melo_api::ApiError>) -> *mut c_char {
    result
        .ok()
        .and_then(|json| CString::new(json).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

#[no_mangle]
pub extern "C" fn melo_ios_pane_layout_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    anchor_n_gen: i32,
    anchor_octave: i32,
) -> *mut c_char {
    into_c_string(melo_api::whobawi_pane_layout_json(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        anchor_n_gen,
        anchor_octave,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_touch_hits_json(
    layout_json: *const c_char,
    x: f64,
    y: f64,
) -> *mut c_char {
    if layout_json.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(layout_json) = CStr::from_ptr(layout_json).to_str() else {
        return std::ptr::null_mut();
    };
    into_c_string(melo_api::whobawi_touch_hits_json(layout_json, x, y))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_prepare_touch_hits(
    layout_json: *const c_char,
) -> *mut MeloIosPreparedHits {
    if layout_json.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(layout_json) = CStr::from_ptr(layout_json).to_str() else {
        return std::ptr::null_mut();
    };
    let Ok(geometry) = melo_api::WhobawiPreparedHits::from_layout_json(layout_json) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(MeloIosPreparedHits {
        geometry,
        // Space for the count and three points, growing if a query needs more.
        result: Vec::with_capacity(7),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_prepared_touch_hits(
    prepared: *mut MeloIosPreparedHits,
    x: f64,
    y: f64,
) -> *const i32 {
    let Some(prepared) = prepared.as_mut() else {
        return std::ptr::null();
    };
    let Ok(points) = prepared.geometry.points(x, y) else {
        return std::ptr::null();
    };
    prepared.result.clear();
    prepared.result.push(points.len() as i32);
    for point in points {
        prepared.result.extend([point.nPer, point.nGen]);
    }
    prepared.result.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_prepared_touch_hits_free(prepared: *mut MeloIosPreparedHits) {
    if !prepared.is_null() {
        drop(Box::from_raw(prepared));
    }
}

#[no_mangle]
pub extern "C" fn melo_ios_note_name_display_label(n_per: i32, n_gen: i32) -> *mut c_char {
    into_c_string(melo_api::note_name_display_label(
        n_per,
        n_gen,
        "melo-canonical-solfa",
    ))
}

#[no_mangle]
pub extern "C" fn melo_ios_is_diatonic(n_gen: i32) -> bool {
    melo_api::is_diatonic(n_gen)
}

#[no_mangle]
pub extern "C" fn melo_ios_dtf0_note_for_period_generator(n_per: i32, n_gen: i32) -> i32 {
    match (i16::try_from(n_per), i16::try_from(n_gen)) {
        (Ok(n_per), Ok(n_gen)) => {
            melo_api::dtf0_note_for_period_generator(n_per, n_gen).map_or(-1, i32::from)
        }
        _ => -1,
    }
}

#[no_mangle]
pub extern "C" fn melo_ios_universal_defaults_json() -> *mut c_char {
    into_c_string(Ok(melo_api::universal_defaults_json()))
}

#[no_mangle]
pub unsafe extern "C" fn melo_ios_string_free(value: *mut c_char) {
    if !value.is_null() {
        drop(CString::from_raw(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_buffer_returns_all_points_and_is_reusable() {
        let layout = melo_ios_pane_layout_json(1000.0, 700.0, 4.0, 18.0, false, 0, 0);
        assert!(!layout.is_null());
        unsafe {
            let prepared = melo_ios_prepare_touch_hits(layout);
            assert!(!prepared.is_null());
            let json = CStr::from_ptr(layout).to_str().unwrap();
            let pane: serde_json::Value = serde_json::from_str(json).unwrap();
            let center = |p, g| {
                let cell = pane["cells"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|cell| {
                        let note = &cell["lattice_point"];
                        note["nPer"].as_i64() == Some(p) && note["nGen"].as_i64() == Some(g)
                    })
                    .unwrap();
                (
                    cell["center"]["x"].as_f64().unwrap(),
                    cell["center"]["y"].as_f64().unwrap(),
                )
            };
            let root = center(0, 0);
            let fifth = center(0, 1);
            let fourth = center(1, -1);
            melo_ios_string_free(layout);

            let x = (root.0 + fifth.0 + fourth.0) / 3.0;
            let y = (root.1 + fifth.1 + fourth.1) / 3.0;
            let result = melo_ios_prepared_touch_hits(prepared, x, y);
            assert!(!result.is_null());
            assert_eq!(*result, 3);
            let mut points = std::slice::from_raw_parts(result.add(1), 6)
                .chunks_exact(2)
                .map(|point| (point[0], point[1]))
                .collect::<Vec<_>>();
            points.sort_unstable();
            assert_eq!(points, [(0, 0), (0, 1), (1, -1)]);

            let result = melo_ios_prepared_touch_hits(prepared, root.0, root.1);
            assert!(!result.is_null());
            assert_eq!(std::slice::from_raw_parts(result, 3), [1, 0, 0]);
            let result = melo_ios_prepared_touch_hits(prepared, -1000.0, -1000.0);
            assert!(!result.is_null());
            assert_eq!(*result, 0);
            assert!(melo_ios_prepared_touch_hits(prepared, f64::NAN, 0.0).is_null());
            melo_ios_prepared_touch_hits_free(prepared);
        }
    }
}
