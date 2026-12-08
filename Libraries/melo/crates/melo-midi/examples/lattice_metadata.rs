// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Encode opaque metadata for a host's already allocated note address.
use melo_midi::LatticeMetadata;
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 7, "group channel key voice sequence nPer nGen");
    let message = LatticeMetadata {
        group: args[0].parse().unwrap(),
        channel: args[1].parse().unwrap(),
        key: args[2].parse().unwrap(),
        voice: args[3].parse().unwrap(),
        sequence: args[4].parse().unwrap(),
        n_per: args[5].parse().unwrap(),
        n_gen: args[6].parse().unwrap(),
    }
    .encode()
    .unwrap();
    println!(
        "{}",
        message
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
}
