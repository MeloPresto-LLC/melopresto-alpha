// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Versioned canonical MusicXML enrichment.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let result = (|| -> Result<String, String> {
        if args.len() == 3 && args[1] == "vectors" {
            let path = std::path::Path::new(&args[2]);
            let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
            let base = path.parent().ok_or("Manifest needs a parent directory")?;
            let mut cases = Vec::new();
            for case in manifest["cases"].as_array().ok_or("Manifest needs cases")? {
                let source = std::fs::read_to_string(base.join(case["source"].as_str().ok_or("Case needs source path")?)).map_err(|error| error.to_string())?;
                let timeline = std::fs::read_to_string(base.join(case["timeline"].as_str().ok_or("Case needs timeline path")?)).map_err(|error| error.to_string())?;
                let musicxml = melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &timeline)?;
                cases.push(serde_json::json!({"piece":case["piece"],"musicxml":musicxml}));
            }
            return serde_json::to_string_pretty(&serde_json::json!({
                "schema":"melo.musicxml-enrichment-vectors.v5",
                "regenerate_with":"cargo run --locked -p melo-musicxml-conversion --example musicxml_v5 -- vectors <manifest.json>",
                "oracle":"Exact canonical XML lookup of complete Kernel-enriched fixture; no pitch or interval arithmetic in the schema repository",
                "cases":cases
            })).map_err(|error| error.to_string());
        }
        if args.len() != 4 || args[1] != "enrich" {
            return Err("usage: musicxml_v5 enrich <source.musicxml> <timeline.json> | vectors <manifest.json>".into());
        }
        let source = std::fs::read_to_string(&args[2]).map_err(|error| error.to_string())?;
        let timeline = std::fs::read_to_string(&args[3]).map_err(|error| error.to_string())?;
        melo_musicxml_conversion::melo_musicxml_enrich_v5(&source, &timeline)
    })();
    match result {
        Ok(output) => print!("{output}"),
        Err(error) => {
            eprintln!("enrich failed: {error}");
            std::process::exit(1);
        }
    }
}
