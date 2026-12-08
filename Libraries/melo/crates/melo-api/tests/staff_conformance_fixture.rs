// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The example program `staff_conformance` prints the checked MeloPresto
//! Staff conformance fixture `melo-staff/tests/fixtures/musicxml_conformance_v1.json`
//! byte for byte (`KERN-015`: the fixture builder is an example program).

#[path = "../examples/staff_conformance.rs"]
#[allow(dead_code)]
mod generator;

#[test]
fn the_example_prints_the_checked_staff_conformance_fixture() {
    let fixture = include_str!("../../melo-staff/tests/fixtures/musicxml_conformance_v1.json");
    assert_eq!(format!("{}\n", generator::conformance_vectors_json()), fixture);
}
