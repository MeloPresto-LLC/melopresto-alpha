// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Narrow command-line bridge for the stock-MusicXML analysis orchestrator.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 || args[1] != "analyze" {
        eprintln!("usage: stock_musicxml_v3 analyze <request.json>");
        std::process::exit(2);
    }
    let request = std::fs::read_to_string(&args[2]).expect("read analysis request");
    match melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(&request) {
        Ok(output) => println!("{output}"),
        Err(error) => {
            eprintln!("analysis failed: {error}");
            std::process::exit(1);
        }
    }
}
