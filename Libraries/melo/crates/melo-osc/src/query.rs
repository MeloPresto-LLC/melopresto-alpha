// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{OscError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OscQueryCapabilities {
    pub native_tuning_state: bool,
    pub native_notes: bool,
    pub native_expression: bool,
    pub diagnostics: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OscQueryHostInfo {
    #[serde(rename = "NAME")]
    pub name: String,
    #[serde(rename = "OSC_IP")]
    pub osc_ip: String,
    #[serde(rename = "OSC_PORT")]
    pub osc_port: u16,
    #[serde(rename = "OSC_TRANSPORT")]
    pub osc_transport: String,
    #[serde(rename = "EXTENSIONS")]
    pub extensions: std::collections::BTreeMap<String, bool>,
}

pub fn native_oscquery_host_info(osc_ip: &str, osc_port: u16, stream: bool) -> Result<String> {
    if osc_ip.is_empty() || osc_port == 0 {
        return Err(OscError::InvalidString);
    }
    let info = OscQueryHostInfo {
        name: "MeloPresto Kernel native OSC v1".to_owned(),
        osc_ip: osc_ip.to_owned(),
        osc_port,
        osc_transport: if stream { "TCP" } else { "UDP" }.to_owned(),
        extensions: [("ACCESS".to_owned(), true), ("RANGE".to_owned(), true)]
            .into_iter()
            .collect(),
    };
    serde_json::to_string(&info).map_err(|_| OscError::InvalidString)
}

pub fn native_oscquery_tree() -> String {
    json!({
        "FULL_PATH": "/",
        "ACCESS": 0,
        "CONTENTS": {
            "melo": {
                "FULL_PATH": "/melo",
                "ACCESS": 0,
                "CONTENTS": {
                    "v1": {
                        "FULL_PATH": "/melo/v1",
                        "DESCRIPTION": "MeloPresto native OSC version 1",
                        "ACCESS": 0,
                        "CONTENTS": {
                            "tuning": {
                                "FULL_PATH": "/melo/v1/tuning",
                                "ACCESS": 0,
                                "CONTENTS": {
                                    "state": {
                                        "FULL_PATH": "/melo/v1/tuning/state",
                                        "DESCRIPTION": "Complete Dynamic Tonality state",
                                        "ACCESS": 2,
                                        "TYPE": "issssssssifffffss",
                                        "RANGE": [{"MIN": 1, "MAX": 1}, {}, {}, {}, {}, {}, {}, {}, {}, {"VALS": [5, 7, 11]}, {}, {"MIN": 0}, {}, {"MIN": 0, "MAX": 100}, {"MIN": -100, "MAX": 100}, {}, {}]
                                    }
                                }
                            },
                            "player_01": {
                                "FULL_PATH": "/melo/v1/player_01",
                                "ACCESS": 0,
                                "CONTENTS": {
                                    "note": {
                                        "FULL_PATH": "/melo/v1/player_01/note",
                                        "ACCESS": 0,
                                        "CONTENTS": {
                                            "on": {"FULL_PATH": "/melo/v1/player_01/note/on", "ACCESS": 2, "TYPE": "iiifsf", "RANGE": [{"MIN": 1}, {}, {"MIN": -17, "MAX": 17}, {"MIN": 0, "MAX": 1}, {}, {}]},
                                            "off": {"FULL_PATH": "/melo/v1/player_01/note/off", "ACCESS": 2, "TYPE": "i", "RANGE": [{"MIN": 1}]}
                                        }
                                    },
                                    "expression": {"FULL_PATH": "/melo/v1/player_01/expression", "ACCESS": 2, "TYPE": "sffff", "RANGE": [{}, {"MIN": -1, "MAX": 1}, {"MIN": -1, "MAX": 1}, {"MIN": 0, "MAX": 1}, {"MIN": 0, "MAX": 1}]}
                                }
                            },
                            "diagnostic": {"FULL_PATH": "/melo/v1/diagnostic", "ACCESS": 2, "TYPE": "iss", "RANGE": [{"MIN": 0}, {}, {}]}
                        }
                    }
                }
            }
        }
    })
    .to_string()
}

pub fn validate_native_oscquery_tree(json_text: &str) -> Result<OscQueryCapabilities> {
    let root: Value = serde_json::from_str(json_text).map_err(|_| OscError::InvalidString)?;
    if root.get("FULL_PATH").and_then(Value::as_str) != Some("/") {
        return Err(OscError::InvalidString);
    }
    let version = at_path(&root, &["CONTENTS", "melo", "CONTENTS", "v1"])?;
    let tuning = at_path(version, &["CONTENTS", "tuning", "CONTENTS", "state"])?;
    let note_on = at_path(
        version,
        &[
            "CONTENTS",
            "player_01",
            "CONTENTS",
            "note",
            "CONTENTS",
            "on",
        ],
    )?;
    let note_off = at_path(
        version,
        &[
            "CONTENTS",
            "player_01",
            "CONTENTS",
            "note",
            "CONTENTS",
            "off",
        ],
    )?;
    let expression = at_path(
        version,
        &["CONTENTS", "player_01", "CONTENTS", "expression"],
    )?;
    let diagnostic = at_path(version, &["CONTENTS", "diagnostic"])?;
    let native_tuning_state = endpoint(tuning, "/melo/v1/tuning/state", "issssssssifffffss");
    let native_notes = endpoint(note_on, "/melo/v1/player_01/note/on", "iiifsf")
        && endpoint(note_off, "/melo/v1/player_01/note/off", "i");
    let native_expression = endpoint(expression, "/melo/v1/player_01/expression", "sffff");
    let diagnostics = endpoint(diagnostic, "/melo/v1/diagnostic", "iss");
    if !(native_tuning_state && native_notes && native_expression && diagnostics) {
        return Err(OscError::InvalidString);
    }
    Ok(OscQueryCapabilities {
        native_tuning_state,
        native_notes,
        native_expression,
        diagnostics,
    })
}

fn at_path<'a>(value: &'a Value, path: &[&str]) -> Result<&'a Value> {
    let mut current = value;
    for segment in path {
        current = current.get(*segment).ok_or(OscError::InvalidString)?;
    }
    Ok(current)
}

fn endpoint(value: &Value, path: &str, type_tags: &str) -> bool {
    value.get("FULL_PATH").and_then(Value::as_str) == Some(path)
        && value.get("TYPE").and_then(Value::as_str) == Some(type_tags)
        && value.get("ACCESS").and_then(Value::as_u64) == Some(2)
        && value
            .get("RANGE")
            .and_then(Value::as_array)
            .is_some_and(|range| range.len() == type_tags.len())
}
