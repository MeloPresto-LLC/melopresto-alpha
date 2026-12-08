// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The text report and the bridge call counters.

use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fmt::Write as _;

/// Collected output text plus, for each bridge operation, how many replies
/// were successes and how many were refusals.
#[derive(Default)]
pub struct Report {
    pub out: String,
    /// operation name -> (success count, refusal count)
    pub bridge_counts: BTreeMap<String, (u32, u32)>,
    /// Cases whose outcome differed from what the case expected.
    pub unexpected: Vec<String>,
}

/// Sends one raw request text through the bridge's public C ABI and returns
/// the reply text exactly as the bridge produced it.
pub fn bridge_raw(request: &str) -> String {
    let c_request = CString::new(request).expect("request has no interior NUL");
    let pointer = melo_musescore_bridge::melo_musescore_bridge_request(c_request.as_ptr());
    assert!(!pointer.is_null());
    let text = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .expect("bridge reply is UTF-8")
        .to_string();
    unsafe { melo_musescore_bridge::melo_musescore_bridge_free(pointer) };
    text
}

impl Report {
    pub fn header(&mut self, section: &str, id: &str) {
        let _ = writeln!(self.out, "## {section} :: {id}");
    }

    pub fn line(&mut self, label: &str, text: &str) {
        let _ = writeln!(self.out, "{label}: {text}");
    }

    /// One block with a single `value:` line.
    pub fn value(&mut self, section: &str, id: &str, text: &str) {
        self.header(section, id);
        self.line("value", text);
    }

    /// Sends a request through the bridge, prints it and the raw reply, and
    /// counts the outcome. `expect` is `Some(true)` for a case that must
    /// succeed, `Some(false)` for one that must be refused, `None` for a
    /// sweep that accepts either. Returns the parsed reply.
    pub fn bridge(&mut self, id: &str, request: &Value, expect: Option<bool>) -> Value {
        self.bridge_text(id, &request.to_string(), expect)
    }

    pub fn bridge_text(&mut self, id: &str, request: &str, expect: Option<bool>) -> Value {
        let reply = bridge_raw(request);
        let parsed: Value = serde_json::from_str(&reply).expect("bridge reply is JSON");
        let ok = parsed["ok"] == Value::Bool(true);
        let op = serde_json::from_str::<Value>(request)
            .ok()
            .and_then(|value| value["op"].as_str().map(str::to_string))
            .unwrap_or_else(|| "(no op)".to_string());
        // An operation the bridge no longer offers must be refused, whatever
        // the case once expected.
        let expect = if crate::bridge::NEVER_SENT.contains(&op.as_str()) {
            Some(false)
        } else {
            expect
        };
        let counts = self.bridge_counts.entry(op.clone()).or_default();
        if ok {
            counts.0 += 1;
        } else {
            counts.1 += 1;
        }
        if let Some(wanted) = expect {
            if wanted != ok {
                self.unexpected.push(format!(
                    "{op} :: {id}: expected {} got {}",
                    if wanted { "success" } else { "refusal" },
                    if ok { "success" } else { "refusal" }
                ));
            }
        }
        self.header("bridge", &format!("{op}.{id}"));
        self.line("request", request);
        self.line("reply", &reply);
        parsed
    }
}

/// A `melo-api` refusal as one line: `<code> <fields as compact JSON> | <message>`.
pub fn refusal(error: &melo_api::ApiError) -> String {
    format!("{} {} | {}", error.code_text(), error.fields_json(), error.message())
}

/// The value inside a successful reply, whether the Kernel returned it as a
/// JSON string (a stored state) or as a JSON value.
pub fn result_value(reply: &Value) -> Value {
    match &reply["result"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        other => other.clone(),
    }
}

/// FNV-1a 64-bit hash of a byte stream, used for audio.
pub struct Fnv64(pub u64);

impl Fnv64 {
    pub fn new() -> Self {
        Fnv64(0xcbf2_9ce4_8422_2325)
    }
    pub fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    pub fn samples(&mut self, samples: &[f32]) {
        for sample in samples {
            self.bytes(&sample.to_le_bytes());
        }
    }
}
