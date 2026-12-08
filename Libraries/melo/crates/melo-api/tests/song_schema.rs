// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "song-schema")]
#[test]
fn schema_comes_from_the_canonical_document_and_keeps_exact_structural_state() {
    let value:serde_json::Value=serde_json::from_str(&melo_api::song_schema_json().unwrap()).unwrap();
    assert_eq!(value["$schema"],"https://json-schema.org/draft/2020-12/schema");
    assert_eq!(value["properties"]["format_version"]["const"],4);
    assert_eq!(value["additionalProperties"],false);
    let definitions=value["$defs"].as_object().unwrap();
    assert_eq!(definitions["StructuralNote"]["properties"]["n_gen"]["type"],"integer");
    assert_eq!(definitions["DtDefinitionDto"]["properties"]["period_monzo"]["maxItems"],5);
    assert!(definitions["StaffConfigurationV3"]["properties"].get("collection_rotation").is_some());
    assert!(definitions["StaffConfigurationV3"]["properties"].get("tonic_ambit").is_some());
    assert!(definitions["SongNote"]["required"].as_array().unwrap().contains(&serde_json::json!("part_id")));
    assert!(value["properties"].get("backing").is_some());
    assert!(value["properties"].get("harmony").is_some());
}
