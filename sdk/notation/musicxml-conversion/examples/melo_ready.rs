// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Source-toolchain bridge through the public Kernel API only.
fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        return Err("usage: melo_ready <derivation-request.json>".into());
    }
    if args[1] == "default-configuration" {
        println!("{}", melo_api::melo_staff_default_configuration_v3_json()?);
        return Ok(());
    }
    let source = std::fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&source).map_err(|e| e.to_string())?;
    let result = if value["schema"] == "melopresto.melo-ready-diatonic-regions.v1" {
        melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(&source)?
    } else {
        melo_musicxml_conversion::melo_ready_derivation_v1_json(&source)?
    };
    println!("{result}");
    Ok(())
}
