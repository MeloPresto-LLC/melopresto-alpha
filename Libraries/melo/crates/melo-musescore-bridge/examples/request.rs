// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Send one JSON request envelope through the MuseScore bridge exactly as
//! the fork does (`melo_musescore_bridge_request`) and print the response.
//! Evidence tooling: lets scripts obtain Kernel answers (e.g. sounding
//! pitches for a playback manifest) from the merged bridge itself, never
//! from a hand-derived formula.
//!
//! usage: request '<json envelope>'   |   request - < envelope.json
//!
//! Milestone 8 evidence example — the banded frame through the same
//! `frame_for_melody` op (options are additive; omit them for today's
//! unbanded frame):
//!   request '{"abi":2,"op":"frame_for_melody","state":{...},"melody":{"notes":[...]},
//!             "declared_extent":"tonic-bounded","options":{"elide_empty_periods":true,"min_band_periods":1}}'
use std::ffi::{CStr, CString};
use std::io::Read;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let envelope = match args.get(1).map(String::as_str) {
        Some("-") => {
            let mut buf = String::new();
            std::io::stdin()
                .read_to_string(&mut buf)
                .expect("read envelope from stdin");
            buf
        }
        Some(text) => text.to_string(),
        None => {
            eprintln!("usage: request '<json envelope>' | request - < envelope.json");
            std::process::exit(2);
        }
    };
    let c_request = CString::new(envelope).expect("envelope has no interior NUL");
    let response = melo_musescore_bridge::melo_musescore_bridge_request(c_request.as_ptr());
    if response.is_null() {
        eprintln!("bridge returned null");
        std::process::exit(1);
    }
    // SAFETY: the bridge returns a NUL-terminated string it allocated; we
    // copy it out and hand it back to the bridge's own free.
    let text = unsafe { CStr::from_ptr(response) }
        .to_string_lossy()
        .into_owned();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(response) };
    println!("{text}");
}
