// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Chord names over JSON lines: one JSON object per input line, one reply
//! per output line, in order. From `Libraries/melo`:
//! `cargo run -q -p melo-api --example chord_name -- --pack melo-canonical-solfa < lines.jsonl`
//!
//! A line with a `request` field asks one `melo-api` function and is answered
//! with `{"reply": …}` or `{"refused": {"code": …, "fields": …, "message": …}}`:
//!
//! - `{"request": "normalize", "record": {…}}`: `chord_name_normalize_json`;
//! - `{"request": "parse", "name": "…"}`: `chord_name_parse_json`;
//! - `{"request": "write", "structure": {…}}`: `chord_name_write_json`;
//! - `{"request": "notes", "name": "…"}`: `chord_name_notes_json`;
//! - `{"request": "tables"}`: `chord_naming_tables_json`;
//! - `{"request": "fold", "notes_nGen": […], "field": "inner"}`: `chord_notes_fold_json`.
//!
//! A request may carry `"pack"`, the note-label pack it is read and written
//! in; otherwise the `--pack` argument's pack is used (default
//! `melo-canonical-solfa`).
//!
//! A line without a `request` field is a chord record: the reply is the
//! record with the fields of `chord_name_normalize_json`'s reply added
//! (`result`, then `name`, `identity`, `structure` and `folds`, or the fields
//! of the other results), or `{"refused": …}`.

use serde_json::{Map, Value};
use std::io::{BufRead, Write};

fn reply(answer: Result<String, melo_api::ApiError>) -> String {
    match answer {
        Ok(reply) => format!("{{\"reply\":{reply}}}"),
        Err(error) => format!("{{\"refused\":{}}}", error.to_json()),
    }
}

fn text(request: &Map<String, Value>, key: &str) -> String {
    match request.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => String::new(),
    }
}

fn answer_request(request: &Map<String, Value>, kind: &str, default_pack: &str) -> String {
    let pack = request.get("pack").and_then(Value::as_str).unwrap_or(default_pack);
    let json_of = |key: &str| request.get(key).map(Value::to_string).unwrap_or_default();
    match kind {
        "provenance" => serde_json::json!({"reply": {"kernel_source_sha256": env!("MELO_KERNEL_SOURCE_SHA256")}}).to_string(),
        "normalize" => reply(melo_api::chord_name_normalize_json(&json_of("record"), pack)),
        "parse" => reply(melo_api::chord_name_parse_json(&text(request, "name"), pack)),
        "write" => reply(melo_api::chord_name_write_json(&json_of("structure"), pack)),
        "notes" => reply(melo_api::chord_name_notes_json(&text(request, "name"), pack)),
        "tables" => reply(melo_api::chord_naming_tables_json(pack)),
        "fold" => {
            let mut fold = request.clone();
            fold.remove("request");
            fold.remove("pack");
            reply(melo_api::chord_notes_fold_json(&Value::Object(fold).to_string()))
        }
        other => format!("{{\"unknown_request\":{}}}", Value::from(other)),
    }
}

fn answer_record(line: &str, pack: &str) -> String {
    match melo_api::chord_name_normalize_json(line, pack) {
        Ok(reply) => {
            let mut record: Map<String, Value> =
                serde_json::from_str(line).expect("a record the Kernel accepted is a JSON object");
            let reply: Map<String, Value> = serde_json::from_str(&reply).expect("the Kernel replies with a JSON object");
            record.extend(reply);
            Value::Object(record).to_string()
        }
        Err(error) => format!("{{\"refused\":{}}}", error.to_json()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pack = match args.iter().position(|arg| arg == "--pack") {
        Some(index) => args.get(index + 1).cloned().unwrap_or_else(|| {
            eprintln!("--pack needs a note-label pack id");
            std::process::exit(2)
        }),
        None => "melo-canonical-solfa".to_string(),
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let line = line.expect("standard input is UTF-8 text");
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Object(request)) => match request.get("request").and_then(Value::as_str) {
                Some(kind) => answer_request(&request, kind, &pack),
                None => answer_record(&line, &pack),
            },
            _ => answer_record(&line, &pack),
        };
        writeln!(out, "{answer}").expect("standard output accepts the reply");
        // A client that keeps this program running reads each reply as soon as it is written.
        out.flush().expect("standard output accepts the reply");
    }
}
