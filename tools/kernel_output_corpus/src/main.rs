// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Prints the Kernel's outputs through `melo-api` and the Score bridge for
//! fixed inputs, so a change can be shown to leave them unchanged (`KERN-015`).
//!
//! Run from `Libraries/melo/`:
//! `cargo run --release -p kernel-output-corpus > before.txt`, make the change,
//! run again into `after.txt`, and `diff before.txt after.txt`. An optional
//! first argument names one section: `bridge`, `geometry`, `tuning`, `staff`,
//! `audio` or `chord`. Nothing here stores expected output: floating-point library
//! results differ in the last bit between machines, so the comparison is
//! always between two runs on one machine.
//!
//! Each case prints a header `## <section> :: <case id>` and then its output
//! lines. A bridge case prints `request: ` and the raw `reply: ` exactly as
//! the bridge returned it; an audio case prints only a hash of the samples.

mod audio;
mod bridge;
mod chord;
mod geometry;
mod report;
mod staff;
mod tuning;

use report::Report;
use std::path::{Path, PathBuf};

pub const SECTIONS: [&str; 6] = ["bridge", "geometry", "tuning", "staff", "audio", "chord"];

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Appends one section's cases to the report.
pub fn run_section(r: &mut Report, name: &str, root: &Path) {
    match name {
        "bridge" => bridge::run(r, root),
        "geometry" => geometry::run(r, &bridge::build_states(&mut Report::default())),
        "tuning" => tuning::run(r, root),
        "staff" => staff::run(r, &bridge::build_states(&mut Report::default())),
        "audio" => audio::run(r, root),
        "chord" => chord::run(r),
        other => panic!("unknown section {other}"),
    }
}

fn main() {
    let filter = std::env::args().nth(1);
    if let Some(name) = &filter {
        if !SECTIONS.contains(&name.as_str()) {
            eprintln!(
                "unknown section {name:?}; sections are {}",
                SECTIONS.join(", ")
            );
            std::process::exit(2);
        }
    }
    let root = repository_root();
    let mut r = Report::default();
    for name in SECTIONS {
        if filter.as_deref().is_none_or(|wanted| wanted == name) {
            run_section(&mut r, name, &root);
        }
    }
    print!("{}", r.out);
    for line in &r.unexpected {
        eprintln!("UNEXPECTED {line}");
    }
    let bridge_ran = filter.as_deref().is_none_or(|wanted| wanted == "bridge");
    let gaps = if bridge_ran {
        bridge::coverage_gaps(&r)
    } else {
        Vec::new()
    };
    for line in &gaps {
        eprintln!("COVERAGE {line}");
    }
    if !r.unexpected.is_empty() || !gaps.is_empty() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(name: &str) -> Report {
        let mut r = Report::default();
        run_section(&mut r, name, &repository_root());
        r
    }

    #[test]
    fn bridge_section_covers_every_operation_with_a_success_and_a_refusal() {
        let r = section("bridge");
        assert!(!r.out.is_empty());
        assert_eq!(bridge::OPERATIONS.len(), 55);
        assert_eq!(bridge::NEVER_SENT.len(), 5);
        assert_eq!(bridge::coverage_gaps(&r), Vec::<String>::new());
        assert_eq!(r.unexpected, Vec::<String>::new());
    }

    #[test]
    fn bridge_and_tuning_sections_are_deterministic() {
        for name in ["bridge", "tuning"] {
            let first = section(name);
            let second = section(name);
            assert!(!first.out.is_empty(), "{name} printed nothing");
            assert!(
                first.out == second.out,
                "{name} output differs between two runs"
            );
        }
    }
}
