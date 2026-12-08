// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Session policy for MeloPresto real-time export: what a receiver is known
//! to support, built-in receiver profiles, capability discovery, and the
//! choice of an output mode from those facts.
//!
//! This is SDK code, not Kernel code (`KERN-002`, `KERN-006`): how an app
//! discovers a receiver and which output mode it picks are the app's policy.
//! The Kernel owns the musical facts these modes carry (`melo-realtime-export`,
//! reached through `melo-api`). One wire framing is taken straight from the
//! MIDI codec crate `melo-midi`, which is outside the Kernel (`KERN-013`,
//! `DEP-008`): a MIDI 1.0 channel voice message as a UMP (Universal MIDI
//! Packet), for `UmpOutput`.

pub mod score_network;
mod melo_support;
pub mod continuous;
pub mod continuous_midi1;
pub mod continuous_midi2;
pub use melo_support::{
    melo_support_state_words, melo_support_unprepared_state, read_melo_support_state, MELO_SUPPORT_STATE_STREAM,
};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use melo_api::{
    MpeEnable, MpePolicy, NoteIdentity, OutputModeName, RealtimeProjectorPolicy, RealtimeProjectorRoute,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityProvenance {
    ManualOverride,
    ReceiverReport,
    ProbeObserved,
    BuiltInProfile,
    ConservativeAssumption,
}

impl CapabilityProvenance {
    const fn precedence(self) -> u8 {
        match self {
            Self::ManualOverride => 4,
            Self::ReceiverReport | Self::ProbeObserved => 3,
            Self::BuiltInProfile => 2,
            Self::ConservativeAssumption => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityKnowledge {
    Confirmed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapabilityValue {
    Boolean(bool),
    Unsigned(u64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityStatus {
    pub knowledge: CapabilityKnowledge,
    pub value: Option<CapabilityValue>,
    pub provenance: CapabilityProvenance,
    pub observed_at: Option<u64>,
}

impl CapabilityStatus {
    pub fn confirmed(
        value: CapabilityValue,
        provenance: CapabilityProvenance,
        observed_at: Option<u64>,
    ) -> Self {
        Self {
            knowledge: CapabilityKnowledge::Confirmed,
            value: Some(value),
            provenance,
            observed_at,
        }
    }

    pub const fn unknown(provenance: CapabilityProvenance, observed_at: Option<u64>) -> Self {
        Self {
            knowledge: CapabilityKnowledge::Unknown,
            value: None,
            provenance,
            observed_at,
        }
    }

    fn merged_with(&self, incoming: Self) -> Self {
        match (self.knowledge, incoming.knowledge) {
            (CapabilityKnowledge::Confirmed, CapabilityKnowledge::Unknown) => self.clone(),
            (CapabilityKnowledge::Unknown, CapabilityKnowledge::Confirmed) => incoming,
            _ => {
                let existing_key = (self.provenance.precedence(), self.observed_at);
                let incoming_key = (incoming.provenance.precedence(), incoming.observed_at);
                if incoming_key >= existing_key {
                    incoming
                } else {
                    self.clone()
                }
            }
        }
    }

    pub fn confirmed_boolean(&self) -> Option<bool> {
        if self.knowledge != CapabilityKnowledge::Confirmed {
            return None;
        }
        match self.value.as_ref() {
            Some(CapabilityValue::Boolean(value)) => Some(*value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityDomain {
    Protocols,
    Profiles,
    Microtuning,
    Controls,
    Resolution,
    Pacing,
    Ordering,
}

pub type CapabilityMap = BTreeMap<String, CapabilityStatus>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointIdentity {
    pub stable_id: String,
    pub firmware: String,
    pub route: String,
}

impl EndpointIdentity {
    pub fn new(
        stable_id: impl Into<String>,
        firmware: impl Into<String>,
        route: impl Into<String>,
    ) -> Self {
        Self {
            stable_id: stable_id.into(),
            firmware: firmware.into(),
            route: route.into(),
        }
    }

    fn cache_key(&self) -> String {
        format!("{}|{}|{}", self.stable_id, self.firmware, self.route)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputCapabilities {
    pub endpoint: EndpointIdentity,
    pub bidirectional: CapabilityStatus,
    pub protocols: CapabilityMap,
    pub profiles: CapabilityMap,
    pub microtuning: CapabilityMap,
    pub controls: CapabilityMap,
    pub resolution: CapabilityMap,
    pub pacing: CapabilityMap,
    pub ordering: CapabilityMap,
    pub cache_key: String,
}

impl OutputCapabilities {
    pub fn new(endpoint: EndpointIdentity) -> Self {
        let cache_key = endpoint.cache_key();
        Self {
            endpoint,
            bidirectional: CapabilityStatus::unknown(
                CapabilityProvenance::ConservativeAssumption,
                None,
            ),
            protocols: BTreeMap::new(),
            profiles: BTreeMap::new(),
            microtuning: BTreeMap::new(),
            controls: BTreeMap::new(),
            resolution: BTreeMap::new(),
            pacing: BTreeMap::new(),
            ordering: BTreeMap::new(),
            cache_key,
        }
    }

    fn map(&self, domain: CapabilityDomain) -> &CapabilityMap {
        match domain {
            CapabilityDomain::Protocols => &self.protocols,
            CapabilityDomain::Profiles => &self.profiles,
            CapabilityDomain::Microtuning => &self.microtuning,
            CapabilityDomain::Controls => &self.controls,
            CapabilityDomain::Resolution => &self.resolution,
            CapabilityDomain::Pacing => &self.pacing,
            CapabilityDomain::Ordering => &self.ordering,
        }
    }

    fn map_mut(&mut self, domain: CapabilityDomain) -> &mut CapabilityMap {
        match domain {
            CapabilityDomain::Protocols => &mut self.protocols,
            CapabilityDomain::Profiles => &mut self.profiles,
            CapabilityDomain::Microtuning => &mut self.microtuning,
            CapabilityDomain::Controls => &mut self.controls,
            CapabilityDomain::Resolution => &mut self.resolution,
            CapabilityDomain::Pacing => &mut self.pacing,
            CapabilityDomain::Ordering => &mut self.ordering,
        }
    }

    pub fn merge_fact(
        &mut self,
        domain: CapabilityDomain,
        key: impl Into<String>,
        incoming: CapabilityStatus,
    ) -> Result<(), String> {
        let key = key.into();
        if key.trim().is_empty() {
            return Err("capability key must not be empty".to_string());
        }
        let map = self.map_mut(domain);
        match map.get(&key) {
            Some(existing) => {
                let merged = existing.merged_with(incoming);
                map.insert(key, merged);
            }
            None => {
                map.insert(key, incoming);
            }
        }
        Ok(())
    }

    pub fn fact(&self, domain: CapabilityDomain, key: &str) -> Option<&CapabilityStatus> {
        self.map(domain).get(key)
    }

    pub fn confirmed_bool(&self, domain: CapabilityDomain, key: &str) -> bool {
        self.fact(domain, key)
            .and_then(CapabilityStatus::confirmed_boolean)
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityAddress {
    pub domain: CapabilityDomain,
    pub key: String,
}

impl CapabilityAddress {
    pub fn new(domain: CapabilityDomain, key: impl Into<String>) -> Self {
        Self {
            domain,
            key: key.into(),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if self.key.trim().is_empty() {
            return Err("capability address key must not be empty".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    BuiltIn,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceAllocationPolicy {
    OmitNewNote,
    ExplicitStealOldest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyMidi1BasicPolicy {
    PolyphonicQuantized,
    MonophonicResidualBend,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileCapabilityFact {
    pub domain: CapabilityDomain,
    pub key: String,
    pub value: CapabilityValue,
    /// Where this fact was observed: a file, and the test in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

impl ProfileCapabilityFact {
    /// The facts about a hosted synthesizer plug-in have one type each, and
    /// the two worded ones have a closed list of words.
    fn validate(&self) -> Result<(), String> {
        use CapabilityDomain::{Microtuning, Ordering, Protocols};
        let flag = matches!(self.value, CapabilityValue::Boolean(_));
        let word = |allowed: &[&str]| matches!(&self.value, CapabilityValue::Text(text) if allowed.contains(&text.as_str()));
        let valid = match (self.domain, self.key.as_str()) {
            (Protocols, "vst3_note_events" | "vst3_midi_mapping" | "clap_note_events" | "clap_midi_events" | "aap_midi_ump" | "auv3_midi_bytes" | "auv3_midi_ump")
            | (
                Microtuning,
                "vst3_note_on_tuning" | "vst3_tuning_expression" | "clap_tuning_expression" | "mpe_pitch_bend_range_settable"
                | "mts_esp_client" | "mts_esp_per_channel" | "mts_esp_held_note_follows" | "mpe_as_midi2_channel_voice"
                | "midi2_note_on_pitch" | "midi2_per_note_pitch_bend" | "midi2_registered_per_note_pitch",
            )
            | (Ordering, "mpe_pitch_bend_follows_note_on") => flag,
            (Microtuning, "mpe_enable") => word(&["already_on", "configuration_message", "receiver_setting"]),
            (Ordering, "note_identity" | "mts_esp_note_identity") => word(&["note_id", "channel_and_key", "key"]),
            _ => true,
        };
        if !valid {
            return Err(format!("receiver profile fact {} has a value of the wrong kind", self.key));
        }
        if self.evidence.as_ref().is_some_and(|evidence| evidence.trim().is_empty()) {
            return Err(format!("receiver profile fact {} names empty evidence", self.key));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndpointProfileMatch {
    pub stable_id_prefix: Option<String>,
    pub firmware_prefix: Option<String>,
    pub route_prefix: Option<String>,
}

impl EndpointProfileMatch {
    pub fn matches(&self, endpoint: &EndpointIdentity) -> bool {
        self.stable_id_prefix
            .as_ref()
            .is_none_or(|prefix| endpoint.stable_id.starts_with(prefix))
            && self
                .firmware_prefix
                .as_ref()
                .is_none_or(|prefix| endpoint.firmware.starts_with(prefix))
            && self
                .route_prefix
                .as_ref()
                .is_none_or(|prefix| endpoint.route.starts_with(prefix))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpressionSemantic {
    Arousal,
    BlueAxis,
    MotionVibratoIntensity,
    TremoloIntensity,
}

impl ExpressionSemantic {
    const fn capability_key(self) -> &'static str {
        match self {
            Self::Arousal => "arousal",
            Self::BlueAxis => "blue_axis",
            Self::MotionVibratoIntensity => "motion_vibrato_intensity",
            Self::TremoloIntensity => "tremolo_intensity",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlScope {
    PerNote,
    Global,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ControlDestination {
    MidiControl {
        controller: u16,
    },
    OscParameter {
        address: String,
        argument_index: u8,
        parameter: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumericRange {
    pub minimum: f32,
    pub maximum: f32,
}

impl NumericRange {
    fn is_valid(self) -> bool {
        self.minimum.is_finite() && self.maximum.is_finite() && self.minimum < self.maximum
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlCurve {
    Linear,
    SmoothStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmoothingPolicy {
    pub time_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityPredicate {
    pub domain: CapabilityDomain,
    pub key: String,
    pub expected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyControlMap {
    pub map_version: u32,
    pub source_semantic: ExpressionSemantic,
    pub scope: ControlScope,
    pub destination: ControlDestination,
    pub source_range: NumericRange,
    pub target_range: NumericRange,
    pub invert: bool,
    pub dead_zone: f32,
    pub curve: ControlCurve,
    pub smoothing: SmoothingPolicy,
    pub preferred_rate: f32,
    pub maximum_rate: f32,
    pub unchanged_threshold: f32,
    pub neutral_value: f32,
    pub required_capability: CapabilityPredicate,
}

impl LegacyControlMap {
    fn validate(&self) -> Result<(), String> {
        if self.map_version == 0
            || !self.source_range.is_valid()
            || !self.target_range.is_valid()
            || !self.dead_zone.is_finite()
            || self.dead_zone < 0.0
            || !self.smoothing.time_ms.is_finite()
            || self.smoothing.time_ms < 0.0
            || !self.preferred_rate.is_finite()
            || !self.maximum_rate.is_finite()
            || self.preferred_rate <= 0.0
            || self.maximum_rate < self.preferred_rate
            || !self.unchanged_threshold.is_finite()
            || self.unchanged_threshold < 0.0
            || !self.neutral_value.is_finite()
            || self.required_capability.key.trim().is_empty()
        {
            return Err(
                "legacy control map contains an invalid version, range, rate, or capability"
                    .to_string(),
            );
        }
        if let ControlDestination::OscParameter {
            address, parameter, ..
        } = &self.destination
        {
            if !address.starts_with('/') || parameter.trim().is_empty() {
                return Err("OSC control destination requires an address and parameter".to_string());
            }
        }
        Ok(())
    }
}

/// The one receiver-profile format this crate reads.
pub const RECEIVER_PROFILE_SCHEMA_VERSION: &str = "melo-receiver-profile/v2";

/// The most notes a receiver profile can state its receiver sounds at
/// once: the voices MeloPresto Support numbers (a test holds it to the
/// Kernel port's own count).
pub const RECEIVER_VOICE_COUNT_MAX: u32 = 64;

/// A stated voice count is a whole number; a profile with none leaves the
/// field out (`null` is not a count).
fn stated_voice_count<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(reader).map(Some)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiverProfile {
    pub schema_version: String,
    pub profile_id: String,
    pub display_name: String,
    pub profile_kind: ProfileKind,
    pub category: ReceiverCategoryKind,
    pub voice_allocation_policy: VoiceAllocationPolicy,
    /// How many notes the receiver sounds at once, when the profile states
    /// it (1 to [`RECEIVER_VOICE_COUNT_MAX`]): the limit at which a sender
    /// ends its oldest held note before it starts another. A profile that
    /// states none leaves the limit to the sender.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "stated_voice_count"
    )]
    pub voice_count: Option<u32>,
    pub basic_midi_policy: LegacyMidi1BasicPolicy,
    pub endpoint_match: EndpointProfileMatch,
    pub facts: Vec<ProfileCapabilityFact>,
    #[serde(default)]
    pub control_maps: Vec<LegacyControlMap>,
    pub source_evidence: Vec<String>,
}

impl ReceiverProfile {
    pub fn from_json(contents: &str) -> Result<Self, String> {
        let profile: Self = serde_json::from_str(contents).map_err(|error| error.to_string())?;
        profile.validate()?;
        Ok(profile)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema_version != RECEIVER_PROFILE_SCHEMA_VERSION {
            return Err(format!(
                "receiver profile states version {}; only {RECEIVER_PROFILE_SCHEMA_VERSION} is read",
                self.schema_version
            ));
        }
        if self.profile_id.trim().is_empty()
            || self.display_name.trim().is_empty()
            || self.facts.is_empty()
            || self.source_evidence.is_empty()
            || self
                .source_evidence
                .iter()
                .any(|item| item.trim().is_empty())
        {
            return Err("receiver profile is incomplete".to_string());
        }
        if let Some(count) = self.voice_count {
            if !(1..=RECEIVER_VOICE_COUNT_MAX).contains(&count) {
                return Err(format!(
                    "receiver profile states a voice count of {count}; one is 1 to {RECEIVER_VOICE_COUNT_MAX}"
                ));
            }
        }
        let mut addresses = BTreeMap::new();
        for fact in &self.facts {
            fact.validate()?;
            let address = CapabilityAddress::new(fact.domain, &fact.key);
            address.validate()?;
            if addresses.insert(address, ()).is_some() {
                return Err("receiver profile repeats a capability fact".to_string());
            }
        }
        let mut mapped_semantics = BTreeMap::new();
        for control_map in &self.control_maps {
            control_map.validate()?;
            if mapped_semantics
                .insert(control_map.source_semantic.capability_key(), ())
                .is_some()
            {
                return Err("receiver profile repeats a legacy expression mapping".to_string());
            }
        }
        Ok(())
    }

    pub fn apply_to(&self, endpoint: EndpointIdentity) -> Result<OutputCapabilities, String> {
        if !self.endpoint_match.matches(&endpoint) {
            return Err("receiver profile does not match this endpoint and firmware".to_string());
        }
        self.facts_for(endpoint)
    }

    /// The profile's facts about an endpoint, whatever the endpoint's name:
    /// for a receiver the user states is behind it.
    fn facts_for(&self, endpoint: EndpointIdentity) -> Result<OutputCapabilities, String> {
        let provenance = match self.profile_kind {
            ProfileKind::BuiltIn => CapabilityProvenance::BuiltInProfile,
            ProfileKind::User => CapabilityProvenance::ManualOverride,
        };
        let mut capabilities = OutputCapabilities::new(endpoint);
        for fact in &self.facts {
            capabilities.merge_fact(
                fact.domain,
                &fact.key,
                CapabilityStatus::confirmed(fact.value.clone(), provenance, None),
            )?;
        }
        for control_map in &self.control_maps {
            capabilities.merge_fact(
                CapabilityDomain::Controls,
                control_map.source_semantic.capability_key(),
                CapabilityStatus::confirmed(CapabilityValue::Boolean(true), provenance, None),
            )?;
        }
        Ok(capabilities)
    }
}

#[derive(Debug, Default)]
pub struct CapabilityCache {
    entries: BTreeMap<String, OutputCapabilities>,
}

impl CapabilityCache {
    pub const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    pub fn insert(&mut self, capabilities: OutputCapabilities) {
        self.entries
            .insert(capabilities.cache_key.clone(), capabilities);
    }

    pub fn get(&self, endpoint: &EndpointIdentity) -> Option<&OutputCapabilities> {
        self.entries.get(&endpoint.cache_key())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryProtocol {
    MidiCapabilityInquiry,
    Midi2Endpoint,
    Midi1Identity,
    OscQuery,
    MeloNativeDescription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryRequest {
    pub request_id: u32,
    pub protocol: DiscoveryProtocol,
    pub endpoint: EndpointIdentity,
    pub requested: Vec<CapabilityAddress>,
}

impl DiscoveryRequest {
    pub fn new(
        request_id: u32,
        protocol: DiscoveryProtocol,
        endpoint: EndpointIdentity,
        requested: Vec<CapabilityAddress>,
    ) -> Result<Self, String> {
        if request_id == 0 || requested.is_empty() {
            return Err(
                "discovery request needs a nonzero identifier and requested facts".to_string(),
            );
        }
        let mut unique = BTreeMap::new();
        for address in &requested {
            address.validate()?;
            if unique.insert(address.clone(), ()).is_some() {
                return Err("discovery request repeats a capability address".to_string());
            }
        }
        Ok(Self {
            request_id,
            protocol,
            endpoint,
            requested,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryReply {
    pub request_id: u32,
    pub endpoint: EndpointIdentity,
    pub complete: bool,
    pub facts: Vec<(CapabilityAddress, CapabilityStatus)>,
}

impl DiscoveryReply {
    pub fn new(
        request_id: u32,
        endpoint: EndpointIdentity,
        complete: bool,
        facts: Vec<(CapabilityAddress, CapabilityStatus)>,
    ) -> Self {
        Self {
            request_id,
            endpoint,
            complete,
            facts,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoverySession {
    request: DiscoveryRequest,
}

impl DiscoverySession {
    pub const fn new(request: DiscoveryRequest) -> Self {
        Self { request }
    }

    pub fn apply_reply(
        &self,
        reply: DiscoveryReply,
        capabilities: &mut OutputCapabilities,
    ) -> Result<(), String> {
        if reply.request_id != self.request.request_id {
            return Err("discovery reply request identifier does not match".to_string());
        }
        if reply.endpoint != self.request.endpoint || reply.endpoint != capabilities.endpoint {
            return Err("discovery reply endpoint or firmware does not match".to_string());
        }
        if !reply.complete {
            return Err("discovery reply is partial and cannot be committed".to_string());
        }
        let mut validated = BTreeMap::new();
        for (address, status) in reply.facts {
            address.validate()?;
            if !self.request.requested.contains(&address)
                || !matches!(
                    status.provenance,
                    CapabilityProvenance::ReceiverReport | CapabilityProvenance::ProbeObserved
                )
                || status.knowledge != CapabilityKnowledge::Confirmed
                || status.value.is_none()
                || validated.insert(address, status).is_some()
            {
                return Err(
                    "discovery reply contains an unrequested, duplicate, or invalid fact"
                        .to_string(),
                );
            }
        }
        if validated.len() != self.request.requested.len() {
            return Err("discovery reply omits a requested capability fact".to_string());
        }
        for (address, status) in validated {
            capabilities.merge_fact(address.domain, address.key, status)?;
        }
        Ok(())
    }

    pub fn record_timeout(
        &self,
        capabilities: &mut OutputCapabilities,
        observed_at: u64,
    ) -> Result<(), String> {
        if capabilities.endpoint != self.request.endpoint {
            return Err("discovery timeout endpoint or firmware does not match".to_string());
        }
        for address in &self.request.requested {
            capabilities.merge_fact(
                address.domain,
                &address.key,
                CapabilityStatus::unknown(CapabilityProvenance::ProbeObserved, Some(observed_at)),
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveryResponderDescription {
    endpoint: EndpointIdentity,
    facts: BTreeMap<CapabilityAddress, CapabilityStatus>,
}

impl DiscoveryResponderDescription {
    pub fn new(
        endpoint: EndpointIdentity,
        facts: Vec<(CapabilityAddress, CapabilityStatus)>,
    ) -> Result<Self, String> {
        let mut validated = BTreeMap::new();
        for (address, status) in facts {
            address.validate()?;
            if status.knowledge != CapabilityKnowledge::Confirmed
                || status.value.is_none()
                || validated.insert(address, status).is_some()
            {
                return Err(
                    "responder description contains a duplicate or invalid fact".to_string()
                );
            }
        }
        if validated.is_empty() {
            return Err("responder description must contain at least one fact".to_string());
        }
        Ok(Self {
            endpoint,
            facts: validated,
        })
    }

    pub fn answer(&self, request: &DiscoveryRequest) -> Result<DiscoveryReply, String> {
        if request.endpoint != self.endpoint
            || request.protocol != DiscoveryProtocol::MeloNativeDescription
        {
            return Err(
                "native description request targets the wrong endpoint or protocol".to_string(),
            );
        }
        let mut facts = Vec::with_capacity(request.requested.len());
        for address in &request.requested {
            let status = self
                .facts
                .get(address)
                .ok_or_else(|| "native description lacks a requested fact".to_string())?;
            facts.push((address.clone(), status.clone()));
        }
        Ok(DiscoveryReply::new(
            request.request_id,
            self.endpoint.clone(),
            true,
            facts,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverCategoryKind {
    #[serde(rename = "melo_compatible")]
    MeloCompatible,
    Legacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiverCategory {
    pub kind: ReceiverCategoryKind,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectionConfidence {
    Confirmed,
    ProfileBacked,
    ManuallyForced,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputMode {
    pub name: OutputModeName,
    pub category: ReceiverCategory,
    pub selected_profile: Option<String>,
    pub reason: String,
    pub confidence: SelectionConfidence,
    pub report_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PitchErrorSummary {
    pub maximum_absolute_cents: Option<f64>,
    pub omitted_notes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCompatibility {
    pub semantic: String,
    pub supported: bool,
    pub detail: String,
    pub provenance: Option<CapabilityProvenance>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QueueCounters {
    pub coalesced: u64,
    pub dropped: u64,
    pub rejected: u64,
    pub protected_releases: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupSummary {
    pub required: Vec<String>,
    pub completed: Vec<String>,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub report_id: String,
    pub endpoint: EndpointIdentity,
    pub selected_mode: OutputModeName,
    pub pitch_error: PitchErrorSummary,
    pub control_results: Vec<ControlCompatibility>,
    pub queue_results: QueueCounters,
    pub setup: SetupSummary,
    pub fallback: Option<OutputModeName>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeSelection {
    pub mode: OutputMode,
    pub report: CompatibilityReport,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StableModeController {
    current: ModeSelection,
    pending: Option<ModeSelection>,
    active_voices: u32,
}

impl StableModeController {
    pub const fn new(current: ModeSelection) -> Self {
        Self {
            current,
            pending: None,
            active_voices: 0,
        }
    }

    pub const fn current(&self) -> &ModeSelection {
        &self.current
    }

    pub const fn pending(&self) -> Option<&ModeSelection> {
        self.pending.as_ref()
    }

    pub const fn active_voice_count(&self) -> u32 {
        self.active_voices
    }

    pub fn note_started(&mut self) -> Result<(), String> {
        self.active_voices = self
            .active_voices
            .checked_add(1)
            .ok_or_else(|| "active voice counter overflow".to_string())?;
        Ok(())
    }

    pub fn note_ended(&mut self) -> Result<bool, String> {
        self.active_voices = self
            .active_voices
            .checked_sub(1)
            .ok_or_else(|| "unmatched note release in mode controller".to_string())?;
        if self.active_voices == 0 {
            if let Some(pending) = self.pending.take() {
                self.current = pending;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn request_change(&mut self, selection: ModeSelection) -> bool {
        if self.active_voices == 0 {
            self.current = selection;
            self.pending = None;
            true
        } else {
            self.pending = Some(selection);
            false
        }
    }
}

fn usable_fact<'a>(
    capabilities: &'a OutputCapabilities,
    domain: CapabilityDomain,
    key: &str,
) -> Option<&'a CapabilityStatus> {
    capabilities.fact(domain, key).filter(|status| {
        status.confirmed_boolean() == Some(true)
            && status.provenance != CapabilityProvenance::ConservativeAssumption
    })
}

fn selection_confidence(facts: &[&CapabilityStatus]) -> SelectionConfidence {
    if facts
        .iter()
        .any(|fact| fact.provenance == CapabilityProvenance::ManualOverride)
    {
        SelectionConfidence::ManuallyForced
    } else if facts
        .iter()
        .any(|fact| fact.provenance == CapabilityProvenance::BuiltInProfile)
    {
        SelectionConfidence::ProfileBacked
    } else {
        SelectionConfidence::Confirmed
    }
}

pub fn select_output_mode(
    capabilities: &OutputCapabilities,
    category: ReceiverCategoryKind,
    report_id: impl Into<String>,
) -> ModeSelection {
    select_output_mode_with_profile(capabilities, category, report_id, None)
        .expect("selection without a profile cannot fail profile validation")
}

pub fn select_output_mode_with_profile(
    capabilities: &OutputCapabilities,
    category: ReceiverCategoryKind,
    report_id: impl Into<String>,
    profile: Option<&ReceiverProfile>,
) -> Result<ModeSelection, String> {
    if profile.is_some_and(|profile| {
        profile.category != category || !profile.endpoint_match.matches(&capabilities.endpoint)
    }) {
        return Err(
            "selected profile does not match the receiver category, endpoint, or firmware"
                .to_string(),
        );
    }
    Ok(choose_output_mode(capabilities, category, report_id, profile))
}

/// The mode for these facts. The profile, if any, is the one the facts came
/// from: matched by the endpoint's name, or stated by the user.
fn choose_output_mode(
    capabilities: &OutputCapabilities,
    category: ReceiverCategoryKind,
    report_id: impl Into<String>,
    profile: Option<&ReceiverProfile>,
) -> ModeSelection {
    let midi1 = usable_fact(capabilities, CapabilityDomain::Protocols, "midi1");
    let midi2 = usable_fact(capabilities, CapabilityDomain::Protocols, "midi2");
    let osc = usable_fact(capabilities, CapabilityDomain::Protocols, "osc");
    let native_midi2 = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "melo_native_midi2",
    );
    let native_osc = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "melo_native_osc",
    );
    let per_note_pitch = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "midi2_per_note_pitch",
    );
    let mpe = usable_fact(capabilities, CapabilityDomain::Microtuning, "mpe");
    let mts = usable_fact(capabilities, CapabilityDomain::Microtuning, "mts");
    let legacy_osc_map = usable_fact(capabilities, CapabilityDomain::Controls, "legacy_osc_map");
    // A synthesizer plug-in that the app hosts. The three facts after it say
    // which forms of per-note pitch the plug-in follows.
    let vst3 = usable_fact(capabilities, CapabilityDomain::Protocols, "vst3_note_events");
    // MPE reaches a VST3 plug-in only as writes to the parameters it maps to
    // MIDI controllers.
    let vst3_midi = usable_fact(capabilities, CapabilityDomain::Protocols, "vst3_midi_mapping");
    let vst3_expression = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "vst3_tuning_expression",
    );
    let vst3_field = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "vst3_note_on_tuning",
    );
    // A hosted CLAP plug-in: whether its note port takes CLAP note events and
    // MIDI bytes, and whether it follows the CLAP tuning note expression.
    let clap_notes = usable_fact(capabilities, CapabilityDomain::Protocols, "clap_note_events");
    let clap_midi = usable_fact(capabilities, CapabilityDomain::Protocols, "clap_midi_events");
    let auv3_midi_bytes = usable_fact(capabilities, CapabilityDomain::Protocols, "auv3_midi_bytes");
    let auv3_midi_ump = usable_fact(capabilities, CapabilityDomain::Protocols, "auv3_midi_ump");
    let clap_expression = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "clap_tuning_expression",
    );
    // MTS-ESP (ODDSound's shared tuning table): the plug-in is a client, it
    // reads a table per MIDI channel, and the host could register as master.
    let mts_esp_client = usable_fact(capabilities, CapabilityDomain::Microtuning, "mts_esp_client");
    let mts_esp_per_channel = usable_fact(
        capabilities,
        CapabilityDomain::Microtuning,
        "mts_esp_per_channel",
    );
    let mts_esp_master = usable_fact(
        capabilities,
        CapabilityDomain::Protocols,
        "mts_esp_master_available",
    );
    // A hosted AAP (Audio Plugins For Android) plug-in: its `midi2` port takes
    // UMP (Universal MIDI Packets), which carry MIDI 1.0 channel voice
    // messages, MPE among them. MTS-ESP is not offered to it: ODDSound's
    // library has no measured Android form.
    let aap = usable_fact(capabilities, CapabilityDomain::Protocols, "aap_midi_ump");
    let hosted_notes = vst3.or(clap_notes).or(clap_midi).or(auv3_midi_bytes).or(auv3_midi_ump);

    let (name, facts, reason): (OutputModeName, Vec<&CapabilityStatus>, &str) = match category {
        ReceiverCategoryKind::MeloCompatible if midi2.is_some() && native_midi2.is_some() => (
            OutputModeName::NativeMidi2,
            vec![midi2.unwrap(), native_midi2.unwrap()],
            "MIDI 2 and the complete MeloPresto-native MIDI contract are confirmed",
        ),
        ReceiverCategoryKind::MeloCompatible if osc.is_some() && native_osc.is_some() => (
            OutputModeName::NativeOsc,
            vec![osc.unwrap(), native_osc.unwrap()],
            "OSC and the complete MeloPresto-native OSC contract are confirmed",
        ),
        _ if vst3.is_some() && vst3_expression.is_some() => (
            OutputModeName::Vst3TuningExpression,
            vec![vst3.unwrap(), vst3_expression.unwrap()],
            "the hosted plug-in follows the VST3 tuning note expression",
        ),
        _ if vst3.is_some() && vst3_field.is_some() => (
            OutputModeName::Vst3NoteOnTuning,
            vec![vst3.unwrap(), vst3_field.unwrap()],
            "the hosted plug-in follows the VST3 note-on tuning field",
        ),
        _ if clap_notes.is_some() && clap_expression.is_some() => (
            OutputModeName::ClapTuningExpression,
            vec![clap_notes.unwrap(), clap_expression.unwrap()],
            "the hosted plug-in follows the CLAP tuning note expression",
        ),
        ReceiverCategoryKind::MeloCompatible => (
            OutputModeName::Unavailable,
            Vec::new(),
            "the receiver is MeloPresto-compatible, but no complete native route is confirmed",
        ),
        ReceiverCategoryKind::Legacy if vst3.is_some() && vst3_midi.is_some() && mpe.is_some() => (
            OutputModeName::LegacyMidi1Mpe,
            vec![vst3.unwrap(), vst3_midi.unwrap(), mpe.unwrap()],
            "the hosted plug-in follows MPE through its MIDI-mapped parameters",
        ),
        ReceiverCategoryKind::Legacy if clap_midi.is_some() && mpe.is_some() => (
            OutputModeName::LegacyMidi1Mpe,
            vec![clap_midi.unwrap(), mpe.unwrap()],
            "the hosted plug-in follows MPE sent as CLAP MIDI events",
        ),
        ReceiverCategoryKind::Legacy if aap.is_some() && mpe.is_some() => (
            OutputModeName::LegacyMidi1Mpe,
            vec![aap.unwrap(), mpe.unwrap()],
            "the hosted plug-in follows MPE sent as Universal MIDI Packets on its midi2 port",
        ),
        ReceiverCategoryKind::Legacy if (auv3_midi_bytes.is_some() || auv3_midi_ump.is_some()) && mpe.is_some() => (
            OutputModeName::LegacyMidi1Mpe,
            vec![auv3_midi_bytes.or(auv3_midi_ump).unwrap(), mpe.unwrap()],
            "the hosted AUv3 instrument follows MPE sent through its MIDI input",
        ),
        ReceiverCategoryKind::Legacy
            if hosted_notes.is_some()
                && mts_esp_client.is_some()
                && mts_esp_per_channel.is_some()
                && mts_esp_master.is_some() =>
        (
            OutputModeName::MtsEspMaster,
            vec![
                hosted_notes.unwrap(),
                mts_esp_client.unwrap(),
                mts_esp_per_channel.unwrap(),
                mts_esp_master.unwrap(),
            ],
            "the hosted plug-in is an MTS-ESP client that reads a tuning table per MIDI channel, and the host can be the MTS-ESP master",
        ),
        ReceiverCategoryKind::Legacy if clap_notes.is_some() || clap_midi.is_some() => (
            OutputModeName::LegacyMidi1Basic,
            vec![clap_notes.or(clap_midi).unwrap()],
            "the hosted plug-in follows key numbers; no form of per-note pitch is confirmed",
        ),
        ReceiverCategoryKind::Legacy if vst3.is_some() => (
            OutputModeName::LegacyMidi1Basic,
            vec![vst3.unwrap()],
            "the hosted plug-in follows key numbers; no form of per-note pitch is confirmed",
        ),
        ReceiverCategoryKind::Legacy if aap.is_some() => (
            OutputModeName::LegacyMidi1Basic,
            vec![aap.unwrap()],
            "the hosted plug-in follows key numbers; no form of per-note pitch is confirmed",
        ),
        ReceiverCategoryKind::Legacy if auv3_midi_bytes.is_some() || auv3_midi_ump.is_some() => (
            OutputModeName::LegacyMidi1Basic,
            vec![auv3_midi_bytes.or(auv3_midi_ump).unwrap()],
            "the hosted AUv3 instrument follows key numbers; no form of per-note pitch is confirmed",
        ),
        ReceiverCategoryKind::Legacy if midi2.is_some() && per_note_pitch.is_some() => (
            OutputModeName::LegacyMidi2,
            vec![midi2.unwrap(), per_note_pitch.unwrap()],
            "MIDI 2 and receiver-applied per-note pitch are confirmed",
        ),
        ReceiverCategoryKind::Legacy if midi1.is_some() && mpe.is_some() => (
            OutputModeName::LegacyMidi1Mpe,
            vec![midi1.unwrap(), mpe.unwrap()],
            "MIDI 1 and MPE are confirmed",
        ),
        ReceiverCategoryKind::Legacy if midi1.is_some() && mts.is_some() => (
            OutputModeName::LegacyMidi1Mts,
            vec![midi1.unwrap(), mts.unwrap()],
            "MIDI 1 and MIDI Tuning Standard support are confirmed",
        ),
        ReceiverCategoryKind::Legacy if midi1.is_some() => (
            OutputModeName::LegacyMidi1Basic,
            vec![midi1.unwrap()],
            "MIDI 1 is confirmed; no richer tuning facility is confirmed",
        ),
        ReceiverCategoryKind::Legacy if osc.is_some() && legacy_osc_map.is_some() => (
            OutputModeName::LegacyOscMapped,
            vec![osc.unwrap(), legacy_osc_map.unwrap()],
            "OSC and a validated receiver control map are confirmed",
        ),
        ReceiverCategoryKind::Legacy => (
            OutputModeName::Unavailable,
            Vec::new(),
            "no usable legacy output route is confirmed",
        ),
    };

    let report_id = report_id.into();
    let confidence = if name == OutputModeName::Unavailable {
        SelectionConfidence::Unavailable
    } else {
        selection_confidence(&facts)
    };
    let receiver_category = ReceiverCategory { kind: category };
    let mode = OutputMode {
        name,
        category: receiver_category,
        selected_profile: profile.map(|profile| profile.profile_id.clone()),
        reason: reason.to_string(),
        confidence,
        report_id: report_id.clone(),
    };
    let native = matches!(
        name,
        OutputModeName::NativeMidi2 | OutputModeName::NativeOsc
    );
    let control_results = [
        "arousal",
        "blue_axis",
        "motion_vibrato_intensity",
        "tremolo_intensity",
    ]
    .into_iter()
    .map(|semantic| {
        let fact = capabilities.fact(CapabilityDomain::Controls, semantic);
        let control_map = profile.and_then(|profile| {
            profile
                .control_maps
                .iter()
                .find(|control_map| control_map.source_semantic.capability_key() == semantic)
        });
        let map_is_usable = control_map.is_some_and(|control_map| {
            capabilities
                .fact(
                    control_map.required_capability.domain,
                    &control_map.required_capability.key,
                )
                .and_then(CapabilityStatus::confirmed_boolean)
                == Some(control_map.required_capability.expected)
        });
        let standard_mpe_dimension =
            name == OutputModeName::LegacyMidi1Mpe && matches!(semantic, "arousal" | "blue_axis");
        let standard_midi2_control = name == OutputModeName::LegacyMidi2 && usable_fact(capabilities, CapabilityDomain::Microtuning, "midi2_registered_per_note_pitch").is_some();
        let supported = native
            || standard_midi2_control
            || standard_mpe_dimension
            || if profile.is_some() {
                map_is_usable
            } else {
                fact.and_then(CapabilityStatus::confirmed_boolean) == Some(true)
            };
        ControlCompatibility {
            semantic: semantic.to_string(),
            supported,
            detail: if native {
                "preserved by the selected native mode".to_string()
            } else if standard_midi2_control {
                "emitted as a mappable MIDI 2.0 channel control; receiver assignment determines its effect".to_string()
            } else if standard_mpe_dimension {
                match semantic {
                    "arousal" => {
                        "mapped to MIDI Polyphonic Expression channel pressure".to_string()
                    }
                    "blue_axis" => "combined with tuning in each note's MIDI Polyphonic Expression pitch bend".to_string(),
                    _ => unreachable!("only standard MPE dimensions enter this branch"),
                }
            } else if let Some(control_map) = control_map.filter(|_| map_is_usable) {
                format!(
                    "mapped by profile {} map version {} to {:?}",
                    profile.expect("control map requires a profile").profile_id,
                    control_map.map_version,
                    control_map.destination
                )
            } else {
                "no confirmed receiver mapping".to_string()
            },
            provenance: fact.map(|status| status.provenance),
        }
    })
    .collect();
    let setup_required = match name {
        OutputModeName::NativeMidi2 => {
            vec!["validate MeloPresto identity and native schema".to_string()]
        }
        OutputModeName::LegacyMidi1Mpe => {
            vec!["configure the MPE zone and pitch-bend sensitivity".to_string()]
        }
        OutputModeName::LegacyMidi1Mts => {
            vec!["confirm and initialize the supported tuning-message form".to_string()]
        }
        OutputModeName::NativeOsc => vec!["validate the MeloPresto OSC schema version".to_string()],
        OutputModeName::MtsEspMaster => {
            vec!["register as MTS-ESP master and set every tuning table to 12-edo".to_string()]
        }
        _ => Vec::new(),
    };
    let fallback = match name {
        OutputModeName::LegacyMidi2
        | OutputModeName::LegacyMidi1Mpe
        | OutputModeName::LegacyMidi1Mts
            if midi1.is_some() =>
        {
            Some(OutputModeName::LegacyMidi1Basic)
        }
        OutputModeName::Vst3TuningExpression
        | OutputModeName::Vst3NoteOnTuning
        | OutputModeName::ClapTuningExpression
        | OutputModeName::LegacyMidi1Mpe
        | OutputModeName::MtsEspMaster
            if (vst3.is_some() || clap_notes.is_some() || clap_midi.is_some() || aap.is_some())
                && category == ReceiverCategoryKind::Legacy =>
        {
            Some(OutputModeName::LegacyMidi1Basic)
        }
        _ => None,
    };
    let report = CompatibilityReport {
        report_id,
        endpoint: capabilities.endpoint.clone(),
        selected_mode: name,
        pitch_error: PitchErrorSummary {
            maximum_absolute_cents: if name == OutputModeName::LegacyMidi1Mts {
                Some(0.0062)
            } else if matches!(
                name,
                OutputModeName::NativeMidi2
                    | OutputModeName::LegacyMidi2
                    | OutputModeName::LegacyMidi1Mpe
                    | OutputModeName::NativeOsc
                    | OutputModeName::Vst3TuningExpression
                    | OutputModeName::Vst3NoteOnTuning
                    | OutputModeName::ClapTuningExpression
                    | OutputModeName::MtsEspMaster
            ) {
                Some(0.0)
            } else {
                None
            },
            omitted_notes: 0,
        },
        control_results,
        queue_results: QueueCounters::default(),
        setup: SetupSummary {
            required: setup_required,
            completed: Vec::new(),
            failures: Vec::new(),
        },
        fallback,
    };
    ModeSelection { mode, report }
}

fn confirmed_fact<'a>(
    capabilities: &'a OutputCapabilities,
    domain: CapabilityDomain,
    key: &str,
) -> Option<&'a CapabilityValue> {
    capabilities
        .fact(domain, key)
        .filter(|status| {
            status.knowledge == CapabilityKnowledge::Confirmed
                && status.provenance != CapabilityProvenance::ConservativeAssumption
        })
        .and_then(|status| status.value.as_ref())
}

fn fact_word<'a>(
    capabilities: &'a OutputCapabilities,
    domain: CapabilityDomain,
    key: &str,
) -> Result<Option<&'a str>, String> {
    match confirmed_fact(capabilities, domain, key) {
        None => Ok(None),
        Some(CapabilityValue::Text(word)) => Ok(Some(word)),
        Some(_) => Err(format!("capability fact {key} must be a word")),
    }
}

fn fact_flag(
    capabilities: &OutputCapabilities,
    domain: CapabilityDomain,
    key: &str,
) -> Result<Option<bool>, String> {
    match confirmed_fact(capabilities, domain, key) {
        None => Ok(None),
        Some(CapabilityValue::Boolean(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("capability fact {key} must be true or false")),
    }
}

/// The MPE (MIDI Polyphonic Expression) specification's bend range on a
/// member channel, in 12-TET steps of 100 cents.
const MPE_SPECIFICATION_PITCH_BEND_RANGE: u64 = 48;
const MPE_MEMBER_CHANNELS: u8 = 15;

/// What the shared projector needs to know about a hosted synthesizer plug-in,
/// read from the plug-in's capability facts for an already selected mode.
///
/// A fact that is not known takes the value the MPE specification states (the
/// configuration message switches MPE on, the range is settable and is 4,800
/// cents), and the bend follows the note-on, which every plug-in measured on
/// 2026-11-23 accepts. A fact with a word this function does not know is
/// refused, so a profile cannot be half understood.
pub fn projector_policy(
    capabilities: &OutputCapabilities,
    mode: OutputModeName,
) -> Result<RealtimeProjectorPolicy, String> {
    let takes = |key| usable_fact(capabilities, CapabilityDomain::Protocols, key).is_some();
    if !["vst3_note_events", "clap_note_events", "clap_midi_events", "aap_midi_ump", "auv3_midi_bytes", "auv3_midi_ump", "midi1"].into_iter().any(takes) {
        return Err("the receiver takes neither a plug-in's note events nor MIDI 1.0 messages".to_string());
    }
    // A plug-in may tell notes apart otherwise as an MTS-ESP client than it
    // does elsewhere: OB-Xf 1.1 tells notes apart by channel once MPE is
    // switched on, which the MTS-ESP mode does not do, and was measured on
    // 2026-11-23 to sound one key once as a client. Such a profile states
    // `mts_esp_note_identity`, which that mode reads first.
    let as_client = match mode {
        OutputModeName::MtsEspMaster => fact_word(capabilities, CapabilityDomain::Ordering, "mts_esp_note_identity")?,
        _ => None,
    };
    let stated = match as_client {
        Some(word) => Some(word),
        None => fact_word(capabilities, CapabilityDomain::Ordering, "note_identity")?,
    };
    let identity = match stated {
        None => NoteIdentity::Unknown,
        Some("note_id") => NoteIdentity::NoteId,
        Some("channel_and_key") => NoteIdentity::ChannelAndKey,
        Some("key") => NoteIdentity::Key,
        Some(other) => return Err(format!("note_identity has the unknown word {other}")),
    };
    let route = match mode {
        OutputModeName::Vst3TuningExpression => RealtimeProjectorRoute::Vst3TuningExpression,
        OutputModeName::Vst3NoteOnTuning => RealtimeProjectorRoute::Vst3NoteOnTuning,
        OutputModeName::ClapTuningExpression => RealtimeProjectorRoute::ClapTuningExpression,
        OutputModeName::LegacyMidi1Basic => RealtimeProjectorRoute::KeyNumberOnly,
        OutputModeName::LegacyMidi1Mpe => {
            let enable = match fact_word(capabilities, CapabilityDomain::Microtuning, "mpe_enable")? {
                None | Some("configuration_message") => MpeEnable::ConfigurationMessage,
                Some("already_on") => MpeEnable::AlreadyOn,
                Some("receiver_setting") => MpeEnable::ReceiverSetting,
                Some(other) => return Err(format!("mpe_enable has the unknown word {other}")),
            };
            let range = match confirmed_fact(
                capabilities,
                CapabilityDomain::Microtuning,
                "mpe_pitch_bend_range_semitones",
            ) {
                None => MPE_SPECIFICATION_PITCH_BEND_RANGE,
                Some(CapabilityValue::Unsigned(range)) => *range,
                Some(_) => return Err("the MPE pitch-bend range must be a whole number".to_string()),
            };
            let range_cents = range
                .checked_mul(100)
                .and_then(|cents| u16::try_from(cents).ok())
                .ok_or_else(|| "the MPE pitch-bend range is too large".to_string())?;
            let settable = fact_flag(
                capabilities,
                CapabilityDomain::Microtuning,
                "mpe_pitch_bend_range_settable",
            )?
            .unwrap_or(true);
            let follows = fact_flag(
                capabilities,
                CapabilityDomain::Ordering,
                "mpe_pitch_bend_follows_note_on",
            )?
            .unwrap_or(true);
            RealtimeProjectorRoute::Mpe(
                MpePolicy::new(MPE_MEMBER_CHANNELS, range_cents, follows, enable, settable)
                    .map_err(|error| format!("the MPE facts do not make a usable policy: {error}"))?,
            )
        }
        // Whether a held note follows a change to its key is the receiver's
        // measured fact; when it is not known, a held note is not moved.
        OutputModeName::MtsEspMaster => RealtimeProjectorRoute::KeyTablePerAccidentalClass {
            held_notes_follow: fact_flag(
                capabilities,
                CapabilityDomain::Microtuning,
                "mts_esp_held_note_follows",
            )?
            .unwrap_or(false),
        },
        _ => return Err("the shared projector has no route for the selected mode".to_string()),
    };
    Ok(RealtimeProjectorPolicy { route, identity })
}

/// The hosted-plug-in formats, each with its route word, written once: the
/// enum, the list of every format and the route words all come from this one
/// table, so a format cannot be added without its route word and without
/// entering every rule that speaks of "any hosted format".
macro_rules! hosted_plugin_formats {
    ($($(#[$doc:meta])* $variant:ident => $route:literal,)+) => {
        /// The plug-in interface through which an app hosts a synthesizer.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum HostedPluginFormat {
            $($(#[$doc])* $variant,)+
        }

        impl HostedPluginFormat {
            /// Every hosted-plug-in format.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The route word of a hosted plug-in of this format; a
            /// hosted-plug-in profile states it in its endpoint match.
            pub const fn route(self) -> &'static str {
                match self {
                    $(Self::$variant => $route,)+
                }
            }
        }
    };
}

hosted_plugin_formats! {
    /// Steinberg's VST3.
    Vst3 => "vst3",
    /// CLAP, the CLever Audio Plug-in interface.
    Clap => "clap",
    /// AAP, Audio Plugins For Android: each synthesizer is its own installed
    /// app, which the host app calls across processes.
    Aap => "aap",
    /// AUv3, Apple's app-extension audio plug-in format.
    AuV3 => "auv3",
}

impl HostedPluginFormat {
    /// The format whose route word this is, if it is one. A receiver profile
    /// whose endpoint match states such a word describes a hosted plug-in of
    /// that format and nothing else.
    pub fn of_route(route: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|format| format.route() == route)
    }
}

/// What a hosted plug-in states about itself when it is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostedPluginReport {
    pub format: HostedPluginFormat,
    /// VST3: the plug-in lists the tuning note expression.
    pub lists_tuning_expression: bool,
    /// VST3: the plug-in maps a parameter to MIDI pitch bend on a member
    /// channel. A VST3 host can deliver an MPE pitch bend only by writing
    /// that parameter.
    pub maps_midi_pitch_bend: bool,
    /// The plug-in takes notes as its format's own note events.
    pub takes_note_events: bool,
    /// CLAP: the plug-in's note port takes MIDI 1.0 bytes.
    pub takes_midi_bytes: bool,
    /// AAP: the plug-in has a `midi2` port, which takes UMP (Universal MIDI
    /// Packets).
    pub takes_universal_midi_packets: bool,
    /// Either format: the host could register as MTS-ESP master now.
    /// (MTS-ESP is ODDSound's shared tuning table, which one master program
    /// sets and client synthesizers read.) This is a fact about the host's
    /// process, not about the plug-in: ODDSound's library is installed and
    /// no other master is registered.
    pub mts_esp_master_available: bool,
}

impl HostedPluginReport {
    pub const fn vst3(lists_tuning_expression: bool, maps_midi_pitch_bend: bool) -> Self {
        Self {
            format: HostedPluginFormat::Vst3,
            lists_tuning_expression,
            maps_midi_pitch_bend,
            takes_note_events: true,
            takes_midi_bytes: false,
            takes_universal_midi_packets: false,
            mts_esp_master_available: false,
        }
    }

    pub const fn clap(takes_note_events: bool, takes_midi_bytes: bool) -> Self {
        Self {
            format: HostedPluginFormat::Clap,
            lists_tuning_expression: false,
            maps_midi_pitch_bend: false,
            takes_note_events,
            takes_midi_bytes,
            takes_universal_midi_packets: false,
            mts_esp_master_available: false,
        }
    }

    /// An AAP plug-in: whether it states a `midi2` port.
    pub const fn aap(has_midi2_port: bool) -> Self {
        Self {
            format: HostedPluginFormat::Aap,
            lists_tuning_expression: false,
            maps_midi_pitch_bend: false,
            takes_note_events: false,
            takes_midi_bytes: false,
            takes_universal_midi_packets: has_midi2_port,
            mts_esp_master_available: false,
        }
    }

    /// An AUv3 instrument's host-reported MIDI input blocks.
    pub const fn auv3(takes_midi_bytes: bool, takes_universal_midi_packets: bool) -> Self {
        Self {
            format: HostedPluginFormat::AuV3,
            lists_tuning_expression: false,
            maps_midi_pitch_bend: false,
            takes_note_events: false,
            takes_midi_bytes,
            takes_universal_midi_packets,
            mts_esp_master_available: false,
        }
    }

    /// The same report with what the host found when it asked whether it
    /// could register as MTS-ESP master.
    pub const fn with_mts_esp_master(self, available: bool) -> Self {
        Self {
            mts_esp_master_available: available,
            ..self
        }
    }
}

/// The identity of a hosted synthesizer plug-in: its format, and the name
/// and version the plug-in states for itself.
pub fn hosted_plugin_endpoint(
    format: HostedPluginFormat,
    plugin_name: &str,
    plugin_version: &str,
) -> EndpointIdentity {
    EndpointIdentity::new(plugin_name, plugin_version, format.route())
}

/// The identity of an installed AAP (Audio Plugins For Android) plug-in.
///
/// Its name is the Android package and the plug-in identifier the AAP host
/// library lists for it, joined by `/`: the package names the installed app,
/// and one app may hold several plug-ins. Its version is the package's
/// version name and version code as Android states them, written
/// `name (code)`, because the four AAP plug-ins measured on 2026-11-23 state
/// no version of their own and share one version name; the version code is
/// what tells one build from the next. The closing parenthesis ends the
/// text, so a profile for build 60 does not match build 600.
pub fn aap_plugin_endpoint(package: &str, plugin_id: &str, version_name: &str, version_code: u64) -> EndpointIdentity {
    hosted_plugin_endpoint(
        HostedPluginFormat::Aap,
        &format!("{package}/{plugin_id}"),
        &format!("{version_name} ({version_code})"),
    )
}

/// The identity of an AUv3 component: Apple's stable `type:subtype:manufacturer`
/// identifier and the hexadecimal component version reported by the host.
pub fn auv3_plugin_endpoint(component_id: &str, component_version: u32) -> EndpointIdentity {
    hosted_plugin_endpoint(HostedPluginFormat::AuV3, component_id, &format!("0x{component_version:08X}"))
}

/// Every receiver profile in a folder: each `.json` file but `schema.json`.
/// A file that is not a valid profile is an error naming the file.
pub fn load_receiver_profiles(folder: &std::path::Path) -> Result<Vec<ReceiverProfile>, String> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|value| value.to_str()) == Some("json")
            && path.file_name().and_then(|value| value.to_str()) != Some("schema.json")
        {
            paths.push(path);
        }
    }
    paths.sort();
    paths
        .iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .map_err(|error| error.to_string())
                .and_then(|text| ReceiverProfile::from_json(&text))
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .collect()
}

/// What an app does with one hosted synthesizer plug-in: the selected mode
/// with its report, and the policy the shared projector is prepared from.
#[derive(Debug, Clone, PartialEq)]
pub struct HostedPluginSelection {
    pub capabilities: OutputCapabilities,
    pub selection: ModeSelection,
    pub policy: RealtimeProjectorPolicy,
    pub note_transport: HostedNoteTransport,
}

/// The form in which a host hands the projected records to the plug-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedNoteTransport {
    /// The format's own note events (VST3 note events, CLAP note events).
    NoteEvents,
    /// MIDI 1.0 bytes on the plug-in's note port: every record goes through
    /// `melo_realtime_projector_midi1`.
    MidiBytes,
    /// UMP (Universal MIDI Packets) on the plug-in's `midi2` port: every
    /// record goes through the same MIDI 1.0 serializer and travels as UMP
    /// message type 2, which `UmpOutput` writes.
    UniversalMidiPackets,
}

/// The one selection for a hosted synthesizer plug-in, used by every app.
///
/// The plug-in's facts come from the profile of its format that matches its
/// name and version, if one does. What the plug-in states about itself are
/// receiver reports: that it takes its format's note events, for CLAP
/// whether its note port takes MIDI bytes, and for AAP whether it has a
/// `midi2` port. That a VST3 plug-in lists the
/// tuning note expression is a receiver report only when the matching
/// profile says nothing about that expression: a profile's fact was measured
/// on that plug-in, and a listing is not a measurement (Actuate 1.4.5 lists
/// the expression and was measured on 2026-11-23 not to follow it). A CLAP
/// note port that takes note events is not proof that the plug-in follows
/// the CLAP tuning note expression; only a profile says that. In the same
/// way an AAP plug-in's `midi2` port is not proof that the plug-in follows
/// MPE or any MIDI 2.0 per-note pitch message; only a profile says that.
/// Whether the host could register as MTS-ESP master is the host's own
/// report, for any format, and is merged last so that no profile can state
/// it.
pub fn select_hosted_plugin(
    plugin_name: &str,
    plugin_version: &str,
    report: HostedPluginReport,
    profiles: &[ReceiverProfile],
    report_id: impl Into<String>,
) -> Result<HostedPluginSelection, String> {
    let (capabilities, selection) = hosted_selection(plugin_name, plugin_version, report, profiles, report_id)?;
    projected(capabilities, selection, report)
}

/// What an app sends one hosted synthesizer plug-in: words of the shared
/// projector, or MeloPresto Support.
#[derive(Debug, Clone, PartialEq)]
pub enum HostedPluginRoute {
    /// The shared projector's records, as [`select_hosted_plugin`] selects them.
    Projected(HostedPluginSelection),
    /// MeloPresto Support (the specification's `NativeMidi2` mode): each
    /// note's lattice position, the stated tuning state and the expression.
    MeloPrestoSupport(HostedNativeSelection),
}

/// A hosted plug-in selected for MeloPresto Support.
#[derive(Debug, Clone, PartialEq)]
pub struct HostedNativeSelection {
    pub capabilities: OutputCapabilities,
    pub selection: ModeSelection,
    pub transport: HostedNativeTransport,
}

/// The form in which a host hands MeloPresto Support to the plug-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedNativeTransport {
    /// UMP (Universal MIDI Packets) on the plug-in's `midi2` port: the
    /// words `melo_api::NativeMidi2Port` writes (MeloPresto's System
    /// Exclusive 8 messages, MIDI 2.0 Note On and Note Off), and the stated
    /// state the port is prepared from, sent once before the notes.
    NativeUniversalMidiPackets,
}

/// The selection for a hosted synthesizer plug-in, MeloPresto Support
/// included. A hosted AAP (Audio Plugins For Android) plug-in whose measured
/// profile is of category `melo_compatible` and confirms MIDI 2 and the
/// MeloPresto-native MIDI contract is sent MeloPresto Support on its
/// `midi2` port; every other selection is [`select_hosted_plugin`]'s.
pub fn select_hosted_plugin_route(
    plugin_name: &str,
    plugin_version: &str,
    report: HostedPluginReport,
    profiles: &[ReceiverProfile],
    report_id: impl Into<String>,
) -> Result<HostedPluginRoute, String> {
    let (capabilities, selection) = hosted_selection(plugin_name, plugin_version, report, profiles, report_id)?;
    if selection.mode.name == OutputModeName::NativeMidi2 {
        let accepts_native = match report.format {
            HostedPluginFormat::Aap => usable_fact(&capabilities, CapabilityDomain::Protocols, "aap_midi_ump").is_some(),
            HostedPluginFormat::AuV3 => usable_fact(&capabilities, CapabilityDomain::Protocols, "auv3_midi_ump").is_some(),
            HostedPluginFormat::Vst3 | HostedPluginFormat::Clap => false,
        };
        if accepts_native {
            return Ok(HostedPluginRoute::MeloPrestoSupport(HostedNativeSelection {
                capabilities,
                selection,
                transport: HostedNativeTransport::NativeUniversalMidiPackets,
            }));
        }
        return Err(match report.format {
            HostedPluginFormat::Aap => "MeloPresto Support is sent on the plug-in's midi2 port, and this plug-in states none",
            HostedPluginFormat::AuV3 => "MeloPresto Support is sent on the AUv3's MIDI 2 input, and this component exposes none",
            HostedPluginFormat::Vst3 | HostedPluginFormat::Clap => "MeloPresto Support has no native MIDI 2 input on this hosted format",
        }.to_string());
    }
    projected(capabilities, selection, report).map(HostedPluginRoute::Projected)
}

/// The facts and the mode for one hosted plug-in (see [`select_hosted_plugin`]).
fn hosted_selection(
    plugin_name: &str,
    plugin_version: &str,
    report: HostedPluginReport,
    profiles: &[ReceiverProfile],
    report_id: impl Into<String>,
) -> Result<(OutputCapabilities, ModeSelection), String> {
    let endpoint = hosted_plugin_endpoint(report.format, plugin_name, plugin_version);
    let hosted = |profile: &&ReceiverProfile| {
        profile.endpoint_match.route_prefix.as_deref() == Some(report.format.route())
            && profile.endpoint_match.matches(&endpoint)
    };
    let specificity = |profile: &ReceiverProfile| {
        let length = |prefix: &Option<String>| prefix.as_ref().map_or(0, String::len);
        (
            length(&profile.endpoint_match.stable_id_prefix),
            length(&profile.endpoint_match.firmware_prefix),
        )
    };
    // The most specific match wins; equal matches go to the first profile id.
    let profile = profiles.iter().filter(hosted).min_by(|left, right| {
        specificity(right)
            .cmp(&specificity(left))
            .then_with(|| left.profile_id.cmp(&right.profile_id))
    });
    let mut capabilities = match profile {
        Some(profile) => profile.apply_to(endpoint)?,
        None => OutputCapabilities::new(endpoint),
    };
    let reported = |value| {
        CapabilityStatus::confirmed(
            CapabilityValue::Boolean(value),
            CapabilityProvenance::ReceiverReport,
            None,
        )
    };
    match report.format {
        HostedPluginFormat::Vst3 => {
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "vst3_note_events",
                reported(report.takes_note_events),
            )?;
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "vst3_midi_mapping",
                reported(report.maps_midi_pitch_bend),
            )?;
            let measured = capabilities
                .fact(CapabilityDomain::Microtuning, "vst3_tuning_expression")
                .is_some();
            if report.lists_tuning_expression && !measured {
                capabilities.merge_fact(
                    CapabilityDomain::Microtuning,
                    "vst3_tuning_expression",
                    reported(true),
                )?;
            }
        }
        HostedPluginFormat::Clap => {
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "clap_note_events",
                reported(report.takes_note_events),
            )?;
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "clap_midi_events",
                reported(report.takes_midi_bytes),
            )?;
        }
        HostedPluginFormat::Aap => {
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "aap_midi_ump",
                reported(report.takes_universal_midi_packets),
            )?;
        }
        HostedPluginFormat::AuV3 => {
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "auv3_midi_bytes",
                reported(report.takes_midi_bytes),
            )?;
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "auv3_midi_ump",
                reported(report.takes_universal_midi_packets),
            )?;
            capabilities.merge_fact(
                CapabilityDomain::Protocols,
                "midi2",
                reported(report.takes_universal_midi_packets),
            )?;
            if !report.takes_midi_bytes && !report.takes_universal_midi_packets {
                return Err("this AUv3 instrument exposes no MIDI input".to_string());
            }
        }
    }
    capabilities.merge_fact(
        CapabilityDomain::Protocols,
        "mts_esp_master_available",
        reported(report.mts_esp_master_available),
    )?;
    let category = profile.map_or(ReceiverCategoryKind::Legacy, |profile| profile.category);
    let selection = select_output_mode_with_profile(&capabilities, category, report_id, profile)?;
    Ok((capabilities, selection))
}

/// The shared projector's policy and transport for a hosted plug-in's mode.
fn projected(
    capabilities: OutputCapabilities,
    selection: ModeSelection,
    report: HostedPluginReport,
) -> Result<HostedPluginSelection, String> {
    let policy = projector_policy(&capabilities, selection.mode.name)
        .map_err(|error| format!("{} ({})", error, selection.mode.reason))?;
    // MPE is MIDI, so a CLAP note port is sent it as MIDI bytes; so is every
    // route when the note port takes no CLAP note events. A VST3 host has no
    // MIDI bytes to send: it writes MPE's controllers to mapped parameters.
    // An AAP plug-in takes everything as UMP on its `midi2` port.
    let note_transport = match report.format {
        HostedPluginFormat::Aap | HostedPluginFormat::AuV3 => HostedNoteTransport::UniversalMidiPackets,
        HostedPluginFormat::Clap
            if matches!(policy.route, RealtimeProjectorRoute::Mpe(_)) || !report.takes_note_events =>
        {
            HostedNoteTransport::MidiBytes
        }
        HostedPluginFormat::Vst3 | HostedPluginFormat::Clap => HostedNoteTransport::NoteEvents,
    };
    Ok(HostedPluginSelection {
        capabilities,
        selection,
        policy,
        note_transport,
    })
}

/// Receiver profiles from one JSON array, for an app that carries its
/// profiles as a single packaged text.
pub fn receiver_profiles_from_json(text: &str) -> Result<Vec<ReceiverProfile>, String> {
    let documents: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|error| format!("receiver profiles: {error}"))?;
    documents
        .iter()
        .map(|document| ReceiverProfile::from_json(&document.to_string()))
        .collect()
}

/// What a MIDI port states about itself: the transport it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiPortReport {
    /// The port takes a MIDI 1.0 byte stream.
    pub takes_midi1_bytes: bool,
    /// The port takes Universal MIDI Packets (the MIDI 2.0 transport).
    pub takes_universal_midi_packets: bool,
}

impl MidiPortReport {
    pub const fn midi1_bytes() -> Self {
        Self {
            takes_midi1_bytes: true,
            takes_universal_midi_packets: false,
        }
    }

    pub const fn universal_midi_packets() -> Self {
        Self {
            takes_midi1_bytes: false,
            takes_universal_midi_packets: true,
        }
    }
}

/// The mode selected for a MIDI port and, when the shared projector has a
/// route for that mode, the policy it is prepared from. MIDI 1.0 key numbers
/// alone and MPE are projector routes; the MIDI 2.0 modes keep their own
/// encoders and have no policy here.
#[derive(Debug, Clone, PartialEq)]
pub struct MidiPortSelection {
    pub capabilities: OutputCapabilities,
    pub selection: ModeSelection,
    pub policy: Option<RealtimeProjectorPolicy>,
    /// What the user stated about the receiver; `Nothing` when the port's
    /// own name decided.
    pub receiver_statement: ReceiverStatement,
    /// Confirmed support for standard registered per-note absolute pitch on UMP.
    pub midi2_absolute_pitch: bool,
}

/// What the user states about the receiver behind a MIDI port. Over a cable
/// an app learns a port's name, not the synthesizer behind it: a phone joined
/// to a computer by USB (Universal Serial Bus) shows one port named after the
/// phone. An app stores the statement with the port, as this type's JSON
/// (JavaScript Object Notation), for example `{"kind":"mpe_synthesizer"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReceiverStatement {
    /// Nothing is stated: the profile that matches the port's own name, if
    /// one does, gives the facts.
    Nothing,
    /// The receiver follows MIDI 1.0 key numbers alone: each note sounds at
    /// its key's 12-TET (12-tone equal temperament) pitch.
    KeyNumbersAlone,
    /// The receiver is a synthesizer that conforms to MPE (MIDI Polyphonic
    /// Expression): one note per member channel, each with its own pitch
    /// bend, set up by the MPE Configuration Message and Registered Parameter
    /// Number 0 on the member channels. It needs no measured profile.
    MpeSynthesizer,
    /// Standard MIDI 2.0 with Registered Per-Note Controller 3 (absolute pitch).
    Midi2AbsolutePitch,
    /// The receiver is the one a receiver profile for a MIDI port describes.
    Profile { profile_id: String },
    /// A confirmed route of a named receiver, including a lower route the
    /// jammist chose instead of its strongest one.
    ProfileRoute { profile_id: String, mode: OutputModeName },
}

/// One route offered for a selected MIDI destination. The statement is what
/// the app stores and gives back when opening the port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiPortRouteChoice {
    pub receiver: ReceiverStatement,
    pub label: String,
    pub mode: OutputModeName,
    pub recommended: bool,
    pub profile_id: Option<String>,
    pub synth_name: Option<String>,
}

/// One receiver the user may state for a MIDI port, with the words an app
/// shows for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiPortReceiverChoice {
    pub receiver: ReceiverStatement,
    pub label: String,
}

/// A profile describes a receiver that may stand behind a MIDI port when it
/// is not a hosted plug-in's profile (`HostedPluginFormat::of_route`) and it
/// confirms that the receiver takes MIDI 1.0 messages.
fn describes_a_midi_port_receiver(profile: &ReceiverProfile) -> bool {
    let hosted = profile.endpoint_match.route_prefix.as_deref().and_then(HostedPluginFormat::of_route);
    hosted.is_none()
        && profile
            .facts
            .iter()
            .any(|fact| fact.domain == CapabilityDomain::Protocols && (fact.key == "midi1" || fact.key == "midi2") && fact.value == CapabilityValue::Boolean(true))
}

/// The receivers a user may state for a MIDI port, in the order an app lists
/// them: "The destination's name decides" (`ReceiverStatement::Nothing`, so
/// that a user who stated a receiver can let the port's name decide again),
/// "Key numbers alone", "MPE synthesizer", then each profile that describes a
/// receiver behind a MIDI port, by its display name. No hosted plug-in's
/// profile is listed. An app builds neither this list nor its words.
pub fn midi_port_receiver_choices(profiles: &[ReceiverProfile]) -> Vec<MidiPortReceiverChoice> {
    let mut for_a_port: Vec<&ReceiverProfile> =
        profiles.iter().filter(|profile| describes_a_midi_port_receiver(profile)).collect();
    for_a_port.sort_by(|left, right| {
        left.display_name.cmp(&right.display_name).then_with(|| left.profile_id.cmp(&right.profile_id))
    });
    let general = [
        (ReceiverStatement::Nothing, "The destination's name decides"),
        (ReceiverStatement::KeyNumbersAlone, "Key numbers alone"),
        (ReceiverStatement::MpeSynthesizer, "MPE synthesizer"),
        (ReceiverStatement::Midi2AbsolutePitch, "MIDI 2.0 synthesizer (absolute per-note pitch)"),
    ]
    .into_iter()
    .map(|(receiver, label)| MidiPortReceiverChoice { receiver, label: label.to_string() });
    general
        .chain(for_a_port.into_iter().map(|profile| MidiPortReceiverChoice {
            receiver: ReceiverStatement::Profile { profile_id: profile.profile_id.clone() },
            label: profile.display_name.clone(),
        }))
        .collect()
}

fn midi_port_route_label(mode: OutputModeName) -> &'static str {
    match mode {
        OutputModeName::LegacyMidi2 => "MIDI 2.0 per-note pitch",
        OutputModeName::LegacyMidi1Mpe => "MPE (MIDI Polyphonic Expression)",
        OutputModeName::LegacyMidi1Basic => "MIDI 1.0 key numbers",
        _ => "unavailable",
    }
}

/// Executable routes for this port, derived from receiver profiles and the
/// transport the port reports. The automatic entry uses the strongest route
/// the normal selector can actually send. A receiver that the port name does
/// not identify is left on safe key numbers until the jammist identifies it.
pub fn midi_port_route_choices(
    endpoint: EndpointIdentity,
    report: MidiPortReport,
    profiles: &[ReceiverProfile],
) -> Vec<MidiPortRouteChoice> {
    let selection = |receiver: &ReceiverStatement| {
        select_midi_port_for_receiver(endpoint.clone(), report, receiver, profiles, "midi-port-route-menu")
            .ok()
            .filter(|selected| selected.policy.is_some() || selected.midi2_absolute_pitch)
    };
    let mut choices = Vec::new();
    let matched_profile = select_midi_port_for_receiver(
        endpoint.clone(), report, &ReceiverStatement::Nothing, profiles, "midi-port-route-menu",
    ).ok().and_then(|selected| selected.selection.mode.selected_profile);
    if let Some(selected) = selection(&ReceiverStatement::Nothing) {
        let name = selected.selection.mode.selected_profile.as_deref()
            .and_then(|id| profiles.iter().find(|profile| profile.profile_id == id))
            .map_or("", |profile| profile.display_name.as_str());
        let prefix = if name.is_empty() { String::new() } else { format!("{name} — ") };
        choices.push(MidiPortRouteChoice {
            receiver: ReceiverStatement::Nothing,
            label: format!("{prefix}{} (automatic)", midi_port_route_label(selected.selection.mode.name)),
            mode: selected.selection.mode.name,
            recommended: true,
            profile_id: selected.selection.mode.selected_profile,
            synth_name: if name.is_empty() { None } else { Some(name.to_string()) },
        });
    }
    for profile in midi_port_receiver_choices(profiles).into_iter().filter_map(|choice| match choice.receiver {
        ReceiverStatement::Profile { profile_id } => profiles.iter().find(|profile| profile.profile_id == profile_id),
        _ => None,
    }).filter(|profile| matched_profile.as_ref().is_none_or(|id| &profile.profile_id == id)) {
        for mode in [OutputModeName::LegacyMidi2, OutputModeName::LegacyMidi1Mpe, OutputModeName::LegacyMidi1Basic] {
            let receiver = ReceiverStatement::ProfileRoute { profile_id: profile.profile_id.clone(), mode };
            if selection(&receiver).is_some_and(|selected| selected.selection.mode.name == mode) {
                choices.push(MidiPortRouteChoice {
                    receiver,
                    label: format!("{} — {}", profile.display_name, midi_port_route_label(mode)),
                    mode,
                    recommended: false,
                    profile_id: Some(profile.profile_id.clone()),
                    synth_name: Some(profile.display_name.clone()),
                });
            }
        }
    }
    if matched_profile.is_none() {
        for receiver in [ReceiverStatement::KeyNumbersAlone, ReceiverStatement::MpeSynthesizer, ReceiverStatement::Midi2AbsolutePitch] {
            if let Some(selected) = selection(&receiver) {
                let mode = selected.selection.mode.name;
                choices.push(MidiPortRouteChoice {
                    label: format!("Confirm this receiver uses {}", midi_port_route_label(mode)),
                    receiver,
                    mode,
                    recommended: false,
                    profile_id: None,
                    synth_name: None,
                });
            }
        }
    }
    choices
}

/// The one selection for a MIDI port when the user has stated nothing about
/// its receiver; see `select_midi_port_for_receiver`.
pub fn select_midi_port(
    endpoint: EndpointIdentity,
    report: MidiPortReport,
    profiles: &[ReceiverProfile],
    report_id: impl Into<String>,
) -> Result<MidiPortSelection, String> {
    select_midi_port_for_receiver(endpoint, report, &ReceiverStatement::Nothing, profiles, report_id)
}

/// The one selection for a MIDI port, used by every app.
///
/// When the user states nothing, the port's facts come from the receiver
/// profile that matches its name and version, if one does; a profile of a
/// hosted plug-in, which is one whose endpoint match states the route word of
/// any hosted-plug-in format (`HostedPluginFormat::of_route`), never applies
/// to a port. A port with no profile is sent MIDI 1.0 key numbers alone:
/// nothing is assumed about what the synthesizer behind it follows.
///
/// What the user states about the receiver outranks a profile matched by the
/// port's name, because the user is saying what is plugged in now, and no
/// profile is matched by name then. A stated profile gives its own facts with
/// their own provenance, as it would to a port of its name; a stated profile
/// that is a hosted plug-in's, or that does not confirm MIDI 1.0, is refused.
/// "Key numbers alone" and "MPE synthesizer" are recorded as facts with the
/// provenance `ManualOverride`. The selection's `reason` begins with what the
/// user stated, and `receiver_statement` holds it.
///
/// Whatever is stated, the transport the port takes is its own receiver
/// report.
pub fn select_midi_port_for_receiver(
    endpoint: EndpointIdentity,
    report: MidiPortReport,
    statement: &ReceiverStatement,
    profiles: &[ReceiverProfile],
    report_id: impl Into<String>,
) -> Result<MidiPortSelection, String> {
    if *statement == ReceiverStatement::Midi2AbsolutePitch && !report.takes_universal_midi_packets {
        return Err("MIDI 2.0 requires a destination with Universal MIDI Packets transport".into());
    }
    let profile = match statement {
        ReceiverStatement::Nothing => {
            let for_a_port = |profile: &&ReceiverProfile| {
                let hosted = profile.endpoint_match.route_prefix.as_deref().and_then(HostedPluginFormat::of_route);
                hosted.is_none() && profile.endpoint_match.matches(&endpoint)
            };
            let specificity = |profile: &ReceiverProfile| {
                let length = |prefix: &Option<String>| prefix.as_ref().map_or(0, String::len);
                (
                    length(&profile.endpoint_match.stable_id_prefix),
                    length(&profile.endpoint_match.firmware_prefix),
                )
            };
            profiles.iter().filter(for_a_port).min_by(|left, right| {
                specificity(right)
                    .cmp(&specificity(left))
                    .then_with(|| left.profile_id.cmp(&right.profile_id))
            })
        }
        ReceiverStatement::Profile { profile_id } | ReceiverStatement::ProfileRoute { profile_id, .. } => {
            let profile = profiles
                .iter()
                .find(|profile| &profile.profile_id == profile_id)
                .ok_or_else(|| format!("there is no receiver profile {profile_id}"))?;
            if let Some(format) = profile.endpoint_match.route_prefix.as_deref().and_then(HostedPluginFormat::of_route) {
                return Err(format!(
                    "receiver profile {profile_id} describes a hosted {} plug-in, not a receiver behind a MIDI port",
                    format.route()
                ));
            }
            if !describes_a_midi_port_receiver(profile) {
                return Err(format!(
                    "receiver profile {profile_id} does not confirm that its receiver takes MIDI messages"
                ));
            }
            Some(profile)
        }
        ReceiverStatement::KeyNumbersAlone | ReceiverStatement::MpeSynthesizer | ReceiverStatement::Midi2AbsolutePitch => None,
    };
    let mut capabilities = match (profile, statement) {
        (Some(profile), ReceiverStatement::Profile { .. } | ReceiverStatement::ProfileRoute { .. }) => profile.facts_for(endpoint)?,
        (Some(profile), _) => profile.apply_to(endpoint)?,
        (None, _) => OutputCapabilities::new(endpoint),
    };
    let stated = |value| CapabilityStatus::confirmed(value, CapabilityProvenance::ManualOverride, None);
    match statement {
        ReceiverStatement::KeyNumbersAlone => {
            capabilities.merge_fact(CapabilityDomain::Microtuning, "mpe", stated(CapabilityValue::Boolean(false)))?;
            capabilities.merge_fact(CapabilityDomain::Microtuning, "mts", stated(CapabilityValue::Boolean(false)))?;
        }
        ReceiverStatement::MpeSynthesizer => {
            // What a conforming MPE receiver is told by its sender, so that it
            // needs no measured profile (the MPE specification, source
            // SRC-MPE-10): the sender switches MPE on with the MPE
            // Configuration Message, Registered Parameter Number 6 on the
            // manager channel; it states the bend range with Registered
            // Parameter Number 0 on each member channel, and the range is the
            // specification's member-channel default of 48 semitones; and it
            // sends a note's pitch bend before the note's Note On, so that
            // the note starts at its pitch.
            for (domain, key, value) in [
                (CapabilityDomain::Microtuning, "mpe", CapabilityValue::Boolean(true)),
                (CapabilityDomain::Microtuning, "mpe_enable", CapabilityValue::Text("configuration_message".to_string())),
                (
                    CapabilityDomain::Microtuning,
                    "mpe_pitch_bend_range_semitones",
                    CapabilityValue::Unsigned(MPE_SPECIFICATION_PITCH_BEND_RANGE),
                ),
                (CapabilityDomain::Microtuning, "mpe_pitch_bend_range_settable", CapabilityValue::Boolean(true)),
                (CapabilityDomain::Ordering, "mpe_pitch_bend_follows_note_on", CapabilityValue::Boolean(false)),
            ] {
                capabilities.merge_fact(domain, key, stated(value))?;
            }
        }
        ReceiverStatement::Midi2AbsolutePitch => {
            for (domain,key) in [(CapabilityDomain::Protocols,"midi2"),(CapabilityDomain::Microtuning,"midi2_per_note_pitch"),(CapabilityDomain::Microtuning,"midi2_registered_per_note_pitch")] {
                capabilities.merge_fact(domain,key,stated(CapabilityValue::Boolean(true)))?;
            }
        }
        ReceiverStatement::Nothing | ReceiverStatement::Profile { .. } | ReceiverStatement::ProfileRoute { .. } => {}
    }
    let reported = |value| {
        CapabilityStatus::confirmed(
            CapabilityValue::Boolean(value),
            CapabilityProvenance::ReceiverReport,
            None,
        )
    };
    capabilities.merge_fact(
        CapabilityDomain::Protocols,
        "midi1",
        reported(report.takes_midi1_bytes),
    )?;
    if !report.takes_universal_midi_packets {
        // A byte-stream port cannot carry a MIDI 2.0 mode, whatever a profile says of the synthesizer.
        capabilities.merge_fact(CapabilityDomain::Protocols, "midi2", reported(false))?;
    }
    let requested_mode = match statement {
        ReceiverStatement::ProfileRoute { mode, .. } => Some(*mode),
        _ => None,
    };
    let mut route_capabilities = capabilities.clone();
    if let Some(mode) = requested_mode {
        let supported = match mode {
            OutputModeName::LegacyMidi1Basic => report.takes_midi1_bytes && usable_fact(&capabilities, CapabilityDomain::Protocols, "midi1").is_some(),
            OutputModeName::LegacyMidi1Mpe => report.takes_midi1_bytes && usable_fact(&capabilities, CapabilityDomain::Protocols, "midi1").is_some()
                && usable_fact(&capabilities, CapabilityDomain::Microtuning, "mpe").is_some(),
            OutputModeName::LegacyMidi2 => report.takes_universal_midi_packets && usable_fact(&capabilities, CapabilityDomain::Protocols, "midi2").is_some()
                && usable_fact(&capabilities, CapabilityDomain::Microtuning, "midi2_per_note_pitch").is_some()
                && usable_fact(&capabilities, CapabilityDomain::Microtuning, "midi2_registered_per_note_pitch").is_some(),
            _ => false,
        };
        if !supported { return Err(format!("receiver profile does not confirm {:?} on this port", mode)); }
        match mode {
            OutputModeName::LegacyMidi1Basic => {
                route_capabilities.protocols.remove("midi2");
                route_capabilities.microtuning.remove("mpe");
                route_capabilities.microtuning.remove("mts");
            }
            OutputModeName::LegacyMidi1Mpe => { route_capabilities.protocols.remove("midi2"); }
            OutputModeName::LegacyMidi2 => { route_capabilities.protocols.remove("midi1"); }
            _ => unreachable!(),
        }
    }
    let category = if requested_mode.is_some() { ReceiverCategoryKind::Legacy } else { profile.map_or(ReceiverCategoryKind::Legacy, |profile| profile.category) };
    let mut selection = choose_output_mode(&route_capabilities, category, report_id, profile);
    if let Some(mode) = requested_mode {
        if selection.mode.name != mode { return Err(format!("receiver profile cannot use {:?} on this port", mode)); }
    }
    let stated_words = match statement {
        ReceiverStatement::Nothing => None,
        ReceiverStatement::KeyNumbersAlone => Some("the user states that the receiver follows key numbers alone".to_string()),
        ReceiverStatement::MpeSynthesizer => {
            Some("the user states that the receiver is a conforming MPE synthesizer".to_string())
        }
        ReceiverStatement::Midi2AbsolutePitch => Some("the user states that the receiver follows MIDI 2.0 registered per-note absolute pitch".into()),
        ReceiverStatement::Profile { profile_id } => Some(format!(
            "the user states that the receiver is {} (receiver profile {profile_id})",
            profile.map_or("", |profile| profile.display_name.as_str())
        )),
        ReceiverStatement::ProfileRoute { profile_id, mode } => Some(format!(
            "the user chose {} for {} (receiver profile {profile_id})",
            midi_port_route_label(*mode), profile.map_or("", |profile| profile.display_name.as_str())
        )),
    };
    if let Some(words) = stated_words {
        selection.mode.reason = format!("{words}; {}", selection.mode.reason);
    }
    let policy = match selection.mode.name {
        OutputModeName::LegacyMidi1Mpe | OutputModeName::LegacyMidi1Basic => {
            Some(projector_policy(&capabilities, selection.mode.name)?)
        }
        _ => None,
    };
    let midi2_absolute_pitch = report.takes_universal_midi_packets && selection.mode.name == OutputModeName::LegacyMidi2
        && usable_fact(&capabilities, CapabilityDomain::Microtuning, "midi2_registered_per_note_pitch").is_some();
    Ok(MidiPortSelection {
        capabilities,
        selection,
        policy,
        receiver_statement: statement.clone(),
        midi2_absolute_pitch,
    })
}

/// One MIDI 1.0 message for a port. `after_note_on` says it follows the
/// note-on of the same note by the smallest step the port can time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiPortPacket {
    pub bytes: Vec<u8>,
    pub after_note_on: bool,
}

/// The shared projector as a source of MIDI 1.0 bytes for one port. It holds
/// which notes sound, so that a reset can release them. Not for an audio
/// thread: it allocates.
#[derive(Debug, Clone)]
pub struct MidiPortOutput {
    projector: melo_api::RealtimeProjector,
    held: Vec<u64>,
}

impl MidiPortOutput {
    pub fn new(policy: RealtimeProjectorPolicy) -> Self {
        Self {
            projector: melo_api::melo_realtime_projector_prepare(policy),
            held: Vec::new(),
        }
    }

    fn project(&mut self, input: melo_api::RealtimeProjectorInput) -> Result<Vec<MidiPortPacket>, String> {
        let mut records = [melo_api::RealtimeProjectorRecord::default(); melo_api::REALTIME_PROJECTOR_SETUP_RECORDS];
        // A record the port cannot carry must leave the projector as it was, so try it on a copy first.
        let mut trial = self.projector.clone();
        let count = melo_api::melo_realtime_projector_project(&mut trial, input, &mut records)
            .map_err(|error| error.to_string())?;
        let packets = records[..count]
            .iter()
            .map(|record| {
                let message = melo_api::melo_realtime_projector_midi1(record).map_err(|error| error.to_string())?;
                Ok(MidiPortPacket {
                    bytes: message.bytes[..usize::from(message.length)].to_vec(),
                    after_note_on: record.after_note_on,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.projector = trial;
        Ok(packets)
    }

    /// The messages that prepare the receiver, before any note.
    pub fn setup(&mut self) -> Result<Vec<MidiPortPacket>, String> {
        self.project(melo_api::RealtimeProjectorInput::setup())
    }

    /// A note by its MIDI 1.0 key number and its offset from that key in cents.
    pub fn note_start(&mut self, voice: u64, key_number: i16, cents: f64, strength: f32) -> Result<Vec<MidiPortPacket>, String> {
        let packets = self.project(melo_api::RealtimeProjectorInput::note_start(voice, key_number, cents, strength))?;
        self.held.push(voice);
        Ok(packets)
    }

    /// A note by its sounding frequency; the Kernel states its key number and offset.
    pub fn note_start_at_frequency(&mut self, voice: u64, frequency_hz: f64, strength: f32) -> Result<Vec<MidiPortPacket>, String> {
        let input = melo_api::RealtimeProjectorInput::note_start_at_frequency(voice, frequency_hz, strength)
            .map_err(|error| error.to_string())?;
        let packets = self.project(input)?;
        self.held.push(voice);
        Ok(packets)
    }

    pub fn note_end(&mut self, voice: u64) -> Result<Vec<MidiPortPacket>, String> {
        let packets = self.project(melo_api::RealtimeProjectorInput::note_end(voice))?;
        self.held.retain(|held| *held != voice);
        Ok(packets)
    }

    /// A new offset, in cents from its key number's 12-TET pitch, for a held
    /// note. A route that sets pitch only at note start refuses it, and
    /// nothing changes.
    pub fn pitch_change(&mut self, voice: u64, cents: f64) -> Result<Vec<MidiPortPacket>, String> {
        self.project(melo_api::RealtimeProjectorInput::pitch_change(voice, cents))
    }

    /// Releases every held note, in the order the notes began, and forgets them.
    pub fn reset(&mut self) -> Vec<MidiPortPacket> {
        let held = std::mem::take(&mut self.held);
        let mut packets = Vec::new();
        for voice in held {
            if let Ok(released) = self.project(melo_api::RealtimeProjectorInput::note_end(voice)) {
                packets.extend(released);
            }
        }
        packets
    }

    /// How many notes are held.
    pub fn held_note_count(&self) -> usize {
        self.held.len()
    }
}

/// One UMP (Universal MIDI Packet), as its 32-bit words. `after_note_on`
/// says it follows the note-on of the same note by the smallest step the
/// receiver's host can time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmpOutputPacket {
    pub words: Vec<u32>,
    pub after_note_on: bool,
}

/// The words that move what follows them in a UMP (Universal MIDI Packet)
/// stream later by the smallest step the stream can state: one JR (Jitter
/// Reduction) Timestamp of one unit, 1/31250 second. A host whose stream
/// carries no time of its own, such as the buffer an AAP (Audio Plugins For
/// Android) host hands a plug-in for one audio block, puts them before a
/// packet marked `after_note_on`.
pub fn ump_smallest_step_words() -> [u32; 1] {
    [melo_midi::jr_timestamp_ump(1).all_words()[0]]
}

/// The shared projector as a source of UMP (Universal MIDI Packet) words for
/// a receiver that takes MIDI 1.0 channel voice messages as UMP, such as an
/// AAP (Audio Plugins For Android) plug-in on its `midi2` port. The records
/// are those a MIDI port is sent, from the same projector and the one
/// MIDI 1.0 serializer; each travels as UMP message type 2 in the stated
/// group, in the records' order and with each record's `after_note_on`
/// mark. Not for an audio thread: it allocates.
#[derive(Debug, Clone)]
pub struct UmpOutput {
    messages: MidiPortOutput,
    group: u8,
}

impl UmpOutput {
    /// `group` is the UMP group of every packet, 0 through 15.
    pub fn new(policy: RealtimeProjectorPolicy, group: u8) -> Result<Self, String> {
        if group > 15 {
            return Err(format!("a UMP group is 0 through 15, not {group}"));
        }
        Ok(Self {
            messages: MidiPortOutput::new(policy),
            group,
        })
    }

    /// The serializer writes one whole channel voice message per record and
    /// the group was checked; anything else is an error for the caller, who
    /// is an app at play, and never a panic.
    fn packets(&self, messages: Vec<MidiPortPacket>) -> Result<Vec<UmpOutputPacket>, String> {
        messages
            .into_iter()
            .map(|message| {
                let packet = melo_midi::midi1_channel_voice_ump(self.group, &message.bytes)
                    .map_err(|error| format!("a record is not one MIDI 1.0 channel voice message: {error}"))?;
                Ok(UmpOutputPacket { words: packet.words().to_vec(), after_note_on: message.after_note_on })
            })
            .collect()
    }

    /// The packets that prepare the receiver, before any note.
    pub fn setup(&mut self) -> Result<Vec<UmpOutputPacket>, String> {
        self.messages.setup().and_then(|messages| self.packets(messages))
    }

    /// A note by its MIDI 1.0 key number and its offset from that key in cents.
    pub fn note_start(&mut self, voice: u64, key_number: i16, cents: f64, strength: f32) -> Result<Vec<UmpOutputPacket>, String> {
        self.messages.note_start(voice, key_number, cents, strength).and_then(|messages| self.packets(messages))
    }

    /// A note by its sounding frequency; the Kernel states its key number and offset.
    pub fn note_start_at_frequency(&mut self, voice: u64, frequency_hz: f64, strength: f32) -> Result<Vec<UmpOutputPacket>, String> {
        self.messages.note_start_at_frequency(voice, frequency_hz, strength).and_then(|messages| self.packets(messages))
    }

    pub fn note_end(&mut self, voice: u64) -> Result<Vec<UmpOutputPacket>, String> {
        self.messages.note_end(voice).and_then(|messages| self.packets(messages))
    }

    /// A new offset, in cents from its key number's 12-TET pitch, for a held
    /// note. A route that sets pitch only at note start refuses it, and
    /// nothing changes.
    pub fn pitch_change(&mut self, voice: u64, cents: f64) -> Result<Vec<UmpOutputPacket>, String> {
        self.messages.pitch_change(voice, cents).and_then(|messages| self.packets(messages))
    }

    /// Releases every held note, in the order the notes began, and forgets them.
    pub fn reset(&mut self) -> Vec<UmpOutputPacket> {
        let messages = self.messages.reset();
        // A release is a Note Off, which is a channel voice message.
        self.packets(messages).unwrap_or_default()
    }

    /// How many notes are held.
    pub fn held_note_count(&self) -> usize {
        self.messages.held_note_count()
    }
}
