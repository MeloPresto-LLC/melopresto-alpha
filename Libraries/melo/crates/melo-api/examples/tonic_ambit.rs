// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Read a tonic key and melody key numbers from standard input.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (tonic, keys): (i32, Vec<i32>) = serde_json::from_reader(std::io::stdin().lock())?;
    println!("{}", melo_api::key_number_tonic_ambit_json(&keys, tonic)?);
    Ok(())
}
