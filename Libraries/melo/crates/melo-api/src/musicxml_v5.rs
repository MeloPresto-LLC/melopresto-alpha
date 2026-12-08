// SPDX-License-Identifier: Apache-2.0
//! V5 XML transcribes canonical facts; no derived reference or terrain is saved.

use crate::error::{api_error, json_reply_unwritable, json_unreadable, ApiError, ApiErrorCode};
use melo_staff::{CheckAfterReading, ReferenceTimeline, StaffConfigurationV3};
use serde_json::{json, Map, Value};

const NAMESPACE: &str = "urn:melopresto:musicxml:5";

/// XML that `roxmltree` refuses, with its position and its own message.
fn document_unreadable(error: roxmltree::Error) -> ApiError {
    let message = error.to_string();
    let position = error.pos();
    let suffix = format!(" at {position}");
    let detail = message.strip_suffix(&suffix).unwrap_or(&message).to_string();
    api_error!(MusicxmlDocumentUnreadable, message; line: position.row, column: position.col, detail: detail)
}

fn attribute_missing(node: roxmltree::Node<'_, '_>, name: &str, message: String) -> ApiError {
    api_error!(MusicxmlAttributeMissing, message; element: node.tag_name().name(), attribute: name)
}

fn staff_number_out_of_range(value: Value, message: &str) -> ApiError {
    api_error!(MusicxmlStaffNumberOutOfRange, message; value: value, min: 1, max: u32::MAX)
}

fn element(node: roxmltree::Node<'_, '_>, name: &str, attributes: &[&str]) -> Result<(), ApiError> {
    if node.tag_name().namespace() != Some(NAMESPACE) || node.tag_name().name() != name {
        return Err(api_error!(MusicxmlElementUnexpected, format!("The element must be melo:{name} in the MeloPresto MusicXML version 5 namespace."); expected: name));
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_some() || !attributes.contains(&attribute.name()) {
            return Err(api_error!(MusicxmlAttributeUnexpected, format!("Unexpected attribute {} on melo:{name}", attribute.name());
                element: name, attribute: attribute.name()));
        }
    }
    Ok(())
}

fn integer(node: roxmltree::Node<'_, '_>, name: &str) -> Result<Value, ApiError> {
    let text = node.attribute(name).ok_or_else(|| attribute_missing(node, name, format!("Missing {name}")))?;
    let unreadable = || api_error!(MusicxmlIntegerUnreadable, format!("Invalid integer {name}"); attribute: name, text: text);
    let number: serde_json::Number = text.parse().map_err(|_| unreadable())?;
    if !number.is_i64() && !number.is_u64() { return Err(unreadable()); }
    Ok(Value::Number(number))
}

fn decimal(node: roxmltree::Node<'_, '_>, name: &str) -> Result<Value, ApiError> {
    let text = node.attribute(name).ok_or_else(|| attribute_missing(node, name, format!("Missing {name}")))?;
    let number: serde_json::Number = text.parse()
        .map_err(|_| api_error!(MusicxmlDecimalUnreadable, format!("Invalid decimal {name}"); attribute: name, text: text))?;
    Ok(Value::Number(number))
}

fn leaf(node: roxmltree::Node<'_, '_>) -> Result<(), ApiError> {
    if node.children().any(|child| child.is_element() || child.is_text() && !child.text().unwrap_or_default().trim().is_empty()) {
        return Err(api_error!(MusicxmlContentUnexpected, format!("Unexpected content in {}", node.tag_name().name());
            element: node.tag_name().name()));
    }
    Ok(())
}

/// Parse exactly one namespaced root record, refusing duplicate or extra authority.
pub fn melo_musicxml_reference_timeline_v5_json(xml: &str) -> Result<String, ApiError> {
    let document = roxmltree::Document::parse(xml).map_err(document_unreadable)?;
    let root = document.root_element();
    element(root, "reference-timeline", &[])?;
    let mut initial = None;
    let mut events = Vec::new();
    for child in root.children().filter(|node| node.is_element()) {
        match child.tag_name().name() {
            "initial-pitch" if initial.is_none() && events.is_empty() => {
                element(child, "initial-pitch", &["step", "alter", "octave"])?;
                leaf(child)?;
                initial = Some(json!({"step":child.attribute("step").ok_or_else(|| attribute_missing(child, "step", "Missing initial step".into()))?,
                    "alter":integer(child,"alter")?, "octave":integer(child,"octave")?}));
            }
            "relative-key-change" if initial.is_some() => {
                element(child, "relative-key-change", &["numerator", "denominator", "n-per", "n-gen"])?;
                leaf(child)?;
                events.push(json!({"at":{"numerator":integer(child,"numerator")?,"denominator":integer(child,"denominator")?},
                    "interval":{"nPer":integer(child,"n-per")?,"nGen":integer(child,"n-gen")?}}));
            }
            _ => return Err(api_error!(MusicxmlReferenceTimelineOrderInvalid,
                "Expected one initial pitch followed only by relative key changes."; element: child.tag_name().name())),
        }
    }
    let timeline: ReferenceTimeline = serde_json::from_value(json!({"schema":"melostaff-reference-v1",
        "initial":initial.ok_or_else(|| api_error!(MusicxmlInitialPitchMissing, "Missing initial pitch"))?,"events":events}))
        .map_err(|error| json_unreadable(ApiErrorCode::MusicxmlReferenceTimelineXmlInvalid, &error, error.to_string()))?;
    let timeline = timeline.check_after_reading("").map_err(super::melo_staff_error)?;
    serde_json::to_string(&timeline).map_err(json_reply_unwritable)
}

/// Transcribe a strict configuration record; validation remains in melo-staff.
pub fn melo_musicxml_staff_configuration_v5_json(xml: &str) -> Result<String, ApiError> {
    let document = roxmltree::Document::parse(xml).map_err(document_unreadable)?;
    let root = document.root_element();
    element(root, "staff-state", &["number"])?;
    if root.has_attribute("number") {
        let number = integer(root,"number")?;
        if number.as_u64().filter(|value| *value > 0 && *value <= u32::MAX as u64).is_none() {
            return Err(staff_number_out_of_range(number, "Staff number must be a positive integer."));
        }
    }
    let mut fields = Map::new();
    fields.insert("schema".into(), json!("melostaff-v3"));
    for child in root.children().filter(|node| node.is_element()) {
        let name = child.tag_name().name();
        let (key, value) = match name {
            "scale" => {
                element(child,name,&[])?;
                let mut steps = Vec::new();
                for step in child.children().filter(|node| node.is_element()) {
                    element(step,"step",&[])?;
                    if step.children().any(|node| node.is_element()) {
                        return Err(api_error!(MusicxmlContentUnexpected, "Unexpected scale-step child"; element: "step"));
                    }
                    steps.push(json!(step.text().unwrap_or_default().trim()));
                }
                ("scale".to_owned(), Value::Array(steps))
            }
            "collection-rotation" | "mode-rotation" | "generator-cents" | "period-cents" | "tonic-ambit" => {
                element(child,name,&[])?;
                if child.children().any(|node| node.is_element()) {
                    return Err(api_error!(MusicxmlContentUnexpected, format!("Unexpected {name} child"); element: name));
                }
                let text = child.text().unwrap_or_default().trim();
                let value = if name == "tonic-ambit" { json!(text) } else {
                    Value::Number(text.parse::<serde_json::Number>()
                        .map_err(|_| api_error!(MusicxmlElementNumberUnreadable, format!("Invalid {name}"); element: name, text: text))?)
                };
                (name.replace('-',"_"), value)
            }
            "tone-diamond" => {
                element(child,name,&["x","y"])?;
                leaf(child)?;
                ("tone_diamond".into(),json!({"x":decimal(child,"x")?,"y":decimal(child,"y")?}))
            }
            "embedding" => {
                element(child,name,&["large-steps","small-steps"])?;
                leaf(child)?;
                ("embedding".into(),json!({"large_steps":integer(child,"large-steps")?,"small_steps":integer(child,"small-steps")?}))
            }
            "extent" => {
                element(child,name,&["lower-n-per","lower-n-gen","upper-n-per","upper-n-gen"])?;
                leaf(child)?;
                ("extent".into(),json!({"lower":{"nPer":integer(child,"lower-n-per")?,"nGen":integer(child,"lower-n-gen")?},
                    "upper":{"nPer":integer(child,"upper-n-per")?,"nGen":integer(child,"upper-n-gen")?}}))
            }
            _ => return Err(api_error!(MusicxmlStaffChildUnexpected,
                format!("Unexpected V5 staff child {name}; references belong only to the composition timeline."); element: name)),
        };
        if fields.insert(key.clone(), value).is_some() {
            return Err(api_error!(MusicxmlStaffFieldDuplicate, format!("Duplicate staff field {key}"); field: key));
        }
    }
    super::melo_staff_stored_configuration_v3_json(&Value::Object(fields).to_string())
}

/// One composition-wide spelled initial anchor and exact-time relative vectors.
pub fn melo_musicxml_reference_timeline_v5_xml(json: &str) -> Result<String, ApiError> {
    let timeline: ReferenceTimeline = serde_json::from_str(json)
        .map_err(|error| json_unreadable(ApiErrorCode::MusicxmlReferenceTimelineJsonUnreadable, &error, error.to_string()))?;
    let timeline = timeline.check_after_reading("").map_err(super::melo_staff_error)?;
    let value = serde_json::to_value(timeline).map_err(json_reply_unwritable)?;
    let initial = &value["initial"];
    let mut out = format!(
        "<melo:reference-timeline>\n  <melo:initial-pitch step=\"{}\" alter=\"{}\" octave=\"{}\"/>",
        initial["step"].as_str().ok_or_else(|| api_error!(MusicxmlReferenceTimelineFieldMissing,
            "missing initial pitch step"; field: "initial.step"))?, initial["alter"], initial["octave"]
    );
    for event in value["events"].as_array().ok_or_else(|| api_error!(MusicxmlReferenceTimelineFieldMissing,
        "missing relative events"; field: "events"))? {
        out.push_str(&format!(
            "\n  <melo:relative-key-change numerator=\"{}\" denominator=\"{}\" n-per=\"{}\" n-gen=\"{}\"/>",
            event["at"]["numerator"], event["at"]["denominator"], event["interval"]["nPer"], event["interval"]["nGen"]
        ));
    }
    out.push_str("\n</melo:reference-timeline>");
    Ok(out)
}

/// Reference-free staff configuration, or its cross-staff comparison form.
/// Requests must be explicitly stripped by the caller before this storage seam.
pub fn melo_musicxml_staff_configuration_v5_xml(json: &str, number: Option<u32>, shared: bool) -> Result<String, ApiError> {
    let state: StaffConfigurationV3 = serde_json::from_str(json)
        .map_err(|error| json_unreadable(ApiErrorCode::MusicxmlStaffConfigurationJsonUnreadable, &error, error.to_string()))?;
    state.validate().map_err(super::melo_staff_error)?;
    if number == Some(0) { return Err(staff_number_out_of_range(json!(0), "staff number must be positive")); }
    let number = number.map(|n| format!(" number=\"{n}\"")).unwrap_or_default();
    // Validated scale tokens come from the interval catalogue; none contain XML metacharacters.
    let steps: String = state.scale.iter().map(|step| format!("<melo:step>{step}</melo:step>")).collect();
    let mut out = format!(
        "<melo:staff-state{number}>\n  <melo:scale>{steps}</melo:scale>\n  <melo:collection-rotation>{}</melo:collection-rotation>\n  <melo:mode-rotation>{}</melo:mode-rotation>\n  <melo:generator-cents>{}</melo:generator-cents>\n  <melo:period-cents>{}</melo:period-cents>",
        state.collection_rotation, state.mode_rotation, state.generator_cents, state.period_cents,
    );
    // The Tone Diamond point is one setting for every staff at each moment,
    // so it stays in the shared comparison form.
    if let Some(point) = state.tone_diamond {
        out.push_str(&format!("\n  <melo:tone-diamond x=\"{}\" y=\"{}\"/>", point.x, point.y));
    }
    out.push_str(&format!(
        "\n  <melo:embedding large-steps=\"{}\" small-steps=\"{}\"/>",
        state.embedding.large_steps, state.embedding.small_steps
    ));
    if !shared {
        out.push_str(&format!("\n  <melo:extent lower-n-per=\"{}\" lower-n-gen=\"{}\" upper-n-per=\"{}\" upper-n-gen=\"{}\"/>",
            state.extent.lower.nPer, state.extent.lower.nGen, state.extent.upper.nPer, state.extent.upper.nGen));
    }
    if let Some(ambit) = state.tonic_ambit {
        let token = serde_json::to_value(ambit).map_err(json_reply_unwritable)?;
        out.push_str(&format!("\n  <melo:tonic-ambit>{}</melo:tonic-ambit>",
            token.as_str().ok_or_else(|| api_error!(MusicxmlTonicAmbitNotText, "invalid tonic ambit"))?));
    }
    out.push_str("\n</melo:staff-state>");
    Ok(out)
}
