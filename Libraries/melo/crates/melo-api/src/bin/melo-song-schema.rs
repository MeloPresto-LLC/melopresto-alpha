// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
fn main()->Result<(),String> {
    println!("{}",melo_api::song_schema_json()?);
    Ok(())
}
