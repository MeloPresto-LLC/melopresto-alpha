// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Prints every `melo-api` error code from `ApiErrorCode::all()`, one JSON
//! object per line: the code text, the variant name, its fields in order and
//! the sentence saying when the Kernel gives it. `tools/error_codes_table.py`
//! reads this list to print the owner's table of codes.

fn main() {
    for code in melo_api::ApiErrorCode::all() {
        println!(
            "{}",
            serde_json::json!({
                "code": code.text(),
                "variant": format!("{code:?}"),
                "fields": code.field_names(),
                "description": code.description(),
            })
        );
    }
}
