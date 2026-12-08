// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The AAP parameter list and `res/xml/aap_metadata.xml`, both made from
//! MeloPresto Synth's own parameter registry and catalog, so that the
//! ranges the host reads and the ranges the plug-in decodes have one source.
//! The file lists the library's two plug-ins, MeloPresto Synth and
//! MeloPresto Singer, in one service: each `plugin` element names the same
//! library, and the factory is asked for one or the other by its unique id.
//! The Gradle build writes the file with the binary
//! `melopresto_synth_aap_metadata`; it is not kept in Git.

use crate::wire::AapParam;
use crate::singer::{SINGER_NAME, SINGER_UNIQUE_ID};
use melo_synth_bridge::melo_synth::registry::{PARAM_INSTRUMENT, PARAM_OUTPUT_VOLUME};
use melo_synth_bridge::melo_synth::MeloSynth;

/// The plug-in's identity in AAP.
pub const PLUGIN_NAME: &str = "MeloPresto Synth";
pub const PLUGIN_UNIQUE_ID: &str = "urn:org.melopresto/synth";
pub const PLUGIN_DEVELOPER: &str = "MeloPresto";
pub const PLUGIN_LIBRARY: &str = "libmelopresto_synth_aap.so";

/// The extensions the plug-in implements (`aap/ext/*.h`).
pub const EXTENSIONS: [&str; 3] = [
    "urn://androidaudioplugin.org/extensions/midi2/v3",
    "urn://androidaudioplugin.org/extensions/state/v4",
    "urn://androidaudioplugin.org/extensions/presets/v4",
];

/// The ports (`urn:org.androidaudioplugin.core` `port` elements): the stereo
/// output and the `midi2` event input.
pub const PORTS: [(&str, &str, &str); 3] = [
    ("output", "audio", "Audio Out L"),
    ("output", "audio", "Audio Out R"),
    ("input", "midi2", "MIDI In"),
];

/// The extensions MeloPresto Singer implements: it has no presets.
pub const SINGER_EXTENSIONS: [&str; 2] = [
    "urn://androidaudioplugin.org/extensions/midi2/v3",
    "urn://androidaudioplugin.org/extensions/state/v4",
];

/// MeloPresto Singer's one parameter, by its AAP index 0: the output level,
/// 0 to 1 (0.8 at first, the VST3 wrapper's default volume).
pub fn singer_params() -> Vec<AapParam> {
    vec![AapParam::Registry {
        id: PARAM_OUTPUT_VOLUME,
        min: 0.0,
        max: 1.0,
        steps: 0,
    }]
}

/// One AAP parameter row: name, minimum, maximum, default, and the names of
/// its values when it is a list.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRow {
    pub param: AapParam,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub values: Vec<String>,
}

/// The AAP parameters, by AAP index: the eight registry parameters in their
/// registry order, then motion vibrato and tremolo.
pub fn param_rows(synth: &MeloSynth) -> Vec<ParamRow> {
    let mut rows: Vec<ParamRow> = synth
        .specs()
        .iter()
        .map(|s| ParamRow {
            param: AapParam::Registry {
                id: s.id,
                min: s.min,
                max: s.max,
                steps: s.step_count,
            },
            name: s.title.to_string(),
            min: s.min,
            max: s.max,
            default: synth.param_plain(s.id).unwrap_or(s.default),
            values: if s.id == PARAM_INSTRUMENT {
                synth.instrument_names()
            } else {
                Vec::new()
            },
        })
        .collect();
    rows.push(ParamRow {
        param: AapParam::MotionVibrato,
        name: "Motion Vibrato".into(),
        min: 0.0,
        max: 1.0,
        default: 0.0,
        values: Vec::new(),
    });
    rows.push(ParamRow {
        param: AapParam::Tremolo,
        name: "Tremolo".into(),
        min: 0.0,
        max: 1.0,
        default: 0.0,
        values: Vec::new(),
    });
    rows
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The text of `res/xml/aap_metadata.xml` for `version`.
pub fn aap_metadata_xml(synth: &MeloSynth, version: &str) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->\n<!-- SPDX-License-Identifier: Apache-2.0 -->\n");
    out.push_str("<!-- Written by melopresto_synth_aap_metadata from MeloPresto Synth's parameter registry; do not edit. -->\n");
    out.push_str("<plugins xmlns=\"urn:org.androidaudioplugin.core\">\n");
    out.push_str(&format!(
        "  <plugin name=\"{}\" category=\"Instrument\" developer=\"{}\" unique-id=\"{}\" version=\"{}\" library=\"{}\">\n",
        escape(PLUGIN_NAME),
        escape(PLUGIN_DEVELOPER),
        escape(PLUGIN_UNIQUE_ID),
        escape(version),
        escape(PLUGIN_LIBRARY)
    ));
    out.push_str("    <extensions>\n");
    for uri in EXTENSIONS {
        out.push_str(&format!("      <extension uri=\"{uri}\" />\n"));
    }
    out.push_str("    </extensions>\n");
    // The ports, stated so that a host reads from the metadata that the
    // plug-in takes Universal MIDI Packets on a `midi2` input.
    out.push_str("    <ports>\n");
    for (direction, content, name) in PORTS {
        out.push_str(&format!(
            "      <port direction=\"{direction}\" content=\"{content}\" name=\"{name}\" />\n"
        ));
    }
    out.push_str("    </ports>\n");
    out.push_str("    <parameters xmlns=\"urn://androidaudioplugin.org/extensions/parameters\">\n");
    for (index, row) in param_rows(synth).iter().enumerate() {
        let head = format!(
            "      <parameter id=\"{index}\" name=\"{}\" minimum=\"{}\" maximum=\"{}\" default=\"{}\"",
            escape(&row.name),
            row.min,
            row.max,
            row.default
        );
        if row.values.is_empty() {
            out.push_str(&head);
            out.push_str(" />\n");
        } else {
            out.push_str(&head);
            out.push_str(">\n");
            for (value, name) in row.values.iter().enumerate() {
                out.push_str(&format!(
                    "        <enumeration value=\"{value}\" name=\"{}\" />\n",
                    escape(name)
                ));
            }
            out.push_str("      </parameter>\n");
        }
    }
    out.push_str("    </parameters>\n  </plugin>\n");
    // MeloPresto Singer: the same library and ports, no presets, one parameter.
    out.push_str(&format!(
        "  <plugin name=\"{}\" category=\"Instrument\" developer=\"{}\" unique-id=\"{}\" version=\"{}\" library=\"{}\">\n",
        escape(SINGER_NAME),
        escape(PLUGIN_DEVELOPER),
        escape(SINGER_UNIQUE_ID),
        escape(version),
        escape(PLUGIN_LIBRARY)
    ));
    out.push_str("    <extensions>\n");
    for uri in SINGER_EXTENSIONS {
        out.push_str(&format!("      <extension uri=\"{uri}\" />\n"));
    }
    out.push_str("    </extensions>\n    <ports>\n");
    for (direction, content, name) in PORTS {
        out.push_str(&format!(
            "      <port direction=\"{direction}\" content=\"{content}\" name=\"{name}\" />\n"
        ));
    }
    out.push_str("    </ports>\n");
    out.push_str("    <parameters xmlns=\"urn://androidaudioplugin.org/extensions/parameters\">\n");
    out.push_str(&format!(
        "      <parameter id=\"0\" name=\"Level\" minimum=\"0\" maximum=\"1\" default=\"{}\" />\n",
        melosinger_support::DEFAULT_LEVEL
    ));
    out.push_str("    </parameters>\n  </plugin>\n</plugins>\n");
    out
}
