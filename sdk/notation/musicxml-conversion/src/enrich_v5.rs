// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Exact single-lane enrichment of a conventional MusicXML score from an
//! authored Reference Pitch timeline and staff configurations. The XML
//! handling and score positions are this tool's; every musical fact (the
//! staff state at a time, each note's lattice identity and sounding
//! frequency, the MeloPresto-MusicXML v5 elements) comes from `melo-api`.

use crate::score_time::ScoreTime;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    measure_index: u32,
    offset_divisions: u32,
    configuration: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Timeline {
    schema: String,
    reference_timeline: Value,
    states: Vec<Entry>,
}

#[derive(Deserialize)]
struct RelativeKeyChange {
    at: ScoreTime,
}

#[derive(Deserialize)]
struct ReferenceEvents {
    events: Vec<RelativeKeyChange>,
}

struct Measure<'a, 'input> {
    node: roxmltree::Node<'a, 'input>,
    at: ScoreTime,
    divisions: u32,
    duration: u32,
    onsets: Vec<(u32, usize)>,
}

fn duration(value: u32, divisions: u32) -> Result<ScoreTime, String> {
    ScoreTime::new(i64::from(value), u64::from(divisions) * 4)
}

fn add(a: ScoreTime, b: ScoreTime) -> Result<ScoreTime, String> {
    a.checked_add(b)
}

/// The staff state at `at`, assembled by `melo_api::melo_staff_request_v3_json`
/// from the configuration history and the Reference Pitch timeline.
fn state_at(history: &[Value], timeline: &str, at: ScoreTime) -> Result<String, String> {
    melo_api::melo_staff_request_v3_json(&Value::Array(history.to_vec()).to_string(), timeline, &at.to_json()).map_err(String::from)
}

fn text<'a, 'input>(node: roxmltree::Node<'a, 'input>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name(name))
        .and_then(|child| child.text())
        .map(str::trim)
}

fn opening_end(source: &str, node: roxmltree::Node<'_, '_>) -> Result<usize, String> {
    // The XML parser already validated quoting. Do not mistake a quoted '>'
    // for the end of an opening tag while preserving the original source.
    let mut quote = None;
    for (offset, byte) in source.as_bytes()[node.range().start..node.range().end]
        .iter()
        .enumerate()
    {
        if quote == Some(*byte) {
            quote = None;
        } else if quote.is_none() && matches!(byte, b'\'' | b'"') {
            quote = Some(*byte);
        } else if quote.is_none() && *byte == b'>' {
            return Ok(node.range().start + offset + 1);
        }
    }
    Err("Unterminated XML opening tag".into())
}

/// Add V5 canonical facts to a conventional single-part, single-staff score.
/// Source pitch spellings are ingestion evidence, not later reference authority.
pub fn melo_musicxml_enrich_v5(source: &str, timeline_json: &str) -> Result<String, String> {
    let timeline: Timeline = serde_json::from_str(timeline_json)
        .map_err(|error| format!("Invalid V5 enrichment input: {error}"))?;
    if timeline.schema != "melo.musicxml-enrichment.v5" {
        return Err("Expected melo.musicxml-enrichment.v5".into());
    }
    if timeline
        .states
        .first()
        .map(|entry| (entry.measure_index, entry.offset_divisions))
        != Some((1, 0))
    {
        return Err("The first configuration must take effect at measure 1 offset 0".into());
    }
    for pair in timeline.states.windows(2) {
        if (pair[0].measure_index, pair[0].offset_divisions)
            >= (pair[1].measure_index, pair[1].offset_divisions)
        {
            return Err("Configuration positions must strictly increase".into());
        }
    }
    let doc = roxmltree::Document::parse_with_options(
        source,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|error| error.to_string())?;
    let root = doc.root_element();
    if !root.has_tag_name("score-partwise") {
        return Err("V5 enrichment requires score-partwise MusicXML".into());
    }
    if doc
        .descendants()
        .filter(|node| node.is_element())
        .any(|node| {
            node.namespaces().any(|ns| {
                ns.name() == Some("melo")
                    || ns.uri().starts_with("urn:melopresto:musicxml:")
                    || ns.uri().starts_with("urn:melo:musicxml:")
            })
        })
    {
        return Err("The document already carries a MeloPresto namespace or reserved prefix; enrichment runs once".into());
    }
    let parts: Vec<_> = root
        .children()
        .filter(|node| node.has_tag_name("part"))
        .collect();
    if parts.len() != 1 {
        return Err("V5 enrichment supports exactly one part".into());
    }
    for node in parts[0].descendants().filter(|node| node.is_element()) {
        if matches!(
            node.tag_name().name(),
            "staves" | "backup" | "forward" | "voice" | "grace"
        ) {
            return Err(format!(
                "Single-lane V5 enrichment does not support {}",
                node.tag_name().name()
            ));
        }
    }
    let zero = ScoreTime::ZERO;
    let mut at = zero;
    let mut divisions = 1_u32;
    let mut measures = Vec::new();
    let mut notes = Vec::new();
    let mut cursors = BTreeSet::from([zero]);
    for node in parts[0]
        .children()
        .filter(|node| node.has_tag_name("measure"))
    {
        let mut onset = 0_u32;
        let mut last_onset = None;
        let mut onsets = Vec::new();
        for child in node.children().filter(|child| child.is_element()) {
            if child.has_tag_name("attributes") {
                if let Some(value) = text(child, "divisions") {
                    if onset != 0 {
                        return Err("Changing divisions inside a measure is outside the single-lane enrichment contract".into());
                    }
                    divisions = value.parse().map_err(|_| "Invalid MusicXML divisions")?;
                    if divisions == 0 {
                        return Err("MusicXML divisions must be positive".into());
                    }
                }
            }
            if !child.has_tag_name("note") {
                continue;
            }
            let chord = child
                .children()
                .any(|element| element.has_tag_name("chord"));
            let current = if chord {
                last_onset.ok_or("A chord note has no preceding onset")?
            } else {
                onset
            };
            let note_at = add(at, duration(current, divisions)?)?;
            cursors.insert(note_at);
            onsets.push((current, child.range().start));
            let length: u32 = text(child, "duration")
                .ok_or("A timed note needs duration")?
                .parse()
                .map_err(|_| "Invalid note duration")?;
            if length == 0 {
                return Err("A timed note needs positive duration".into());
            }
            let mut tie_start = false;
            let mut tie_stop = false;
            for tie in child.children().filter(|element| element.has_tag_name("tie")) {
                if tie.attribute("time-only").is_some() {
                    return Err("Repeat-specific ties are outside single-lane enrichment".into());
                }
                match tie.attribute("type") {
                    Some("start") if !tie_start => tie_start = true,
                    Some("stop") if !tie_stop => tie_stop = true,
                    _ => return Err("Invalid or duplicate tie endpoint".into()),
                }
            }
            if let Some(pitch) = child.children().find(|element| element.has_tag_name("pitch")) {
                notes.push((note_at, add(note_at, duration(length, divisions)?)?, pitch, tie_start, tie_stop));
            } else if tie_start || tie_stop {
                return Err("A tie needs a written pitch".into());
            }
            if !chord {
                last_onset = Some(onset);
                onset = onset
                    .checked_add(length)
                    .ok_or("Measure duration overflow")?;
            }
        }
        measures.push(Measure {
            node,
            at,
            divisions,
            duration: onset,
            onsets,
        });
        at = add(at, duration(onset, divisions)?)?;
        cursors.insert(at);
    }
    if measures.is_empty() {
        return Err("The source has no measures".into());
    }
    let mut history = Vec::new();
    let mut inserts = Vec::new();
    for entry in &timeline.states {
        let measure = entry
            .measure_index
            .checked_sub(1)
            .and_then(|index| measures.get(index as usize))
            .ok_or("Configuration measure is outside the score")?;
        if entry.offset_divisions > measure.duration {
            return Err("Configuration offset exceeds the measure duration".into());
        }
        let time = add(
            measure.at,
            duration(entry.offset_divisions, measure.divisions)?,
        )?;
        if !cursors.contains(&time) || time >= at {
            return Err(
                "Configuration time is outside an editable note onset or measure boundary".into(),
            );
        }
        history.push(json!({"at": time, "configuration": entry.configuration}));
        let block = melo_api::melo_musicxml_staff_configuration_v5_xml(
            &entry.configuration.to_string(),
            None,
            false,
        )?;
        if entry.offset_divisions == 0 {
            let first_note = measure
                .onsets
                .first()
                .map(|(_, offset)| *offset)
                .unwrap_or(measure.node.range().end);
            if let Some(attributes) = measure
                .node
                .children()
                .find(|node| node.has_tag_name("attributes") && node.range().start < first_note)
            {
                let end = attributes.range().end;
                if source[..end].ends_with("/>") {
                    return Err("Use an expanded attributes element for enrichment".into());
                }
                let insert = source[..end]
                    .rfind("</attributes>")
                    .ok_or("Missing attributes close")?;
                inserts.push((insert, format!("\n{block}\n")));
            } else {
                inserts.push((
                    opening_end(source, measure.node)?,
                    format!("\n<attributes>{block}</attributes>\n"),
                ));
            }
        } else {
            let insert = measure
                .onsets
                .iter()
                .find(|(onset, _)| *onset == entry.offset_divisions)
                .map(|(_, offset)| *offset)
                .or_else(|| {
                    (entry.offset_divisions == measure.duration).then(|| {
                        source[..measure.node.range().end]
                            .rfind("</measure>")
                            .unwrap()
                    })
                })
                .ok_or("Configuration offset is not a note onset")?;
            inserts.push((insert, format!("<attributes>{block}</attributes>\n")));
        }
    }
    let reference_timeline = timeline.reference_timeline.to_string();
    let reference_events: ReferenceEvents = serde_json::from_value(timeline.reference_timeline.clone())
        .map_err(|error| format!("Invalid V5 enrichment input: {error}"))?;
    for event in &reference_events.events {
        if !cursors.contains(&event.at) || event.at >= at {
            return Err(
                "Relative key change is outside an editable note onset or measure boundary".into(),
            );
        }
    }
    // Validates the complete history, including future configuration/tuning.
    state_at(&history, &reference_timeline, at)?;
    // Match complete sounding ties by source spelling and exact score time.
    // A coincident sounding pitch is not evidence of the same authored note.
    let mut ties = BTreeMap::new();
    for (note_at, note_end, pitch, tie_start, tie_stop) in notes {
        let spelling = text(pitch, "step").ok_or("Missing pitch step")?;
        if spelling.len() != 1 {
            return Err("Pitch step must be one letter A–G".into());
        }
        let alter: f64 = text(pitch, "alter")
            .unwrap_or("0")
            .parse()
            .map_err(|_| "Invalid pitch accidental")?;
        if !alter.is_finite() || alter.fract() != 0.0 || !(-2.0..=2.0).contains(&alter) {
            return Err("Pitch accidental is outside the supported spelling range".into());
        }
        let octave: i32 = text(pitch, "octave")
            .ok_or("Missing pitch octave; Middle C = C4")?
            .parse()
            .map_err(|_| "Invalid pitch octave; Middle C = C4")?;
        let state = state_at(&history, &reference_timeline, note_at)?;
        let projection: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_from_standard_pitch_json(
            &state,
            spelling.chars().next().unwrap(),
            alter as i32,
            octave,
        )?)
        .map_err(|error| error.to_string())?;
        let frequency_hz = projection["frequency_hz"].as_f64().ok_or("A projection has no sounding frequency")?;
        let identity = (spelling.chars().next().unwrap(), alter as i32, octave);
        if tie_stop {
            let (expected_at, frequency): (ScoreTime, f64) = ties.remove(&identity)
                .ok_or("A tie stop has no start with the same written pitch")?;
            if expected_at != note_at || (frequency - frequency_hz).abs() >= 1e-9 {
                return Err("A full tie has contradictory timing or sounding pitch across the authored state change".into());
            }
        }
        if tie_start && ties.insert(identity, (note_end, frequency_hz)).is_some() {
            return Err("Overlapping tie starts with the same written pitch are ambiguous".into());
        }
        inserts.push((
            pitch.range().end,
            format!(
                "<melo:pitch n-per=\"{}\" n-gen=\"{}\"/>",
                projection["nPer"], projection["nGen"]
            ),
        ));
    }
    if !ties.is_empty() {
        return Err("A tie start has no matching stop inside the source score".into());
    }
    let reference = melo_api::melo_musicxml_reference_timeline_v5_xml(&reference_timeline)?;
    let reference_at = root
        .children()
        .find(|node| {
            node.is_element()
                && matches!(
                    node.tag_name().name(),
                    "defaults" | "credit" | "part-list" | "part"
                )
        })
        .ok_or("Missing MusicXML part list")?
        .range()
        .start;
    inserts.push((reference_at, format!("{reference}\n")));
    inserts.push((
        opening_end(source, root)? - 1,
        " xmlns:melo=\"urn:melopresto:musicxml:5\"".into(),
    ));
    inserts.sort_by_key(|(offset, _)| *offset);
    let mut output = String::with_capacity(source.len() + 4096);
    let mut previous = 0;
    for (offset, value) in inserts {
        output.push_str(&source[previous..offset]);
        output.push_str(&value);
        previous = offset;
    }
    output.push_str(&source[previous..]);
    Ok(output)
}
