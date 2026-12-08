// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Configuration-rate MIDI-CI adoption; profile and definition agreement precede
//! native note traffic. Private research identity is never a public assignment.
use crate::error::{api_error, json_reply_unwritable, json_unreadable, ApiError, ApiErrorCode};
use crate::{DtDefinition, DtDefinitionDto, DtSnapshotDto};
use melo_midi::*;
use serde::Serialize;
use std::result::Result;

const PRIVATE_PROFILE: [u8; 5] = [0x7d, 0, 0, 0x4a, 1];
const RESOURCE: &str = "X-MeloPrestoDefinition";
fn wire(message: &[u8]) -> Result<Vec<u8>, ApiError> {
    sysex7_ump_encode(message, 0)
        .map(|packets| {
            packets
                .into_iter()
                .flat_map(|p| {
                    p.words()
                        .iter()
                        .flat_map(|w| w.to_be_bytes())
                        .collect::<Vec<_>>()
                })
                .collect()
        })
        .map_err(ApiError::from)
}
#[derive(Default, Serialize)]
pub struct MidiCiResult {
    pub outgoing: Vec<Vec<u8>>,
    pub profile_enabled: bool,
    pub definition: Option<DtDefinitionDto>,
    pub definition_acknowledged: bool,
    pub restart_required: bool,
    pub diagnostic: Option<String>,
}
pub struct NativeMidiCi {
    muid: Muid,
    peer: Option<Muid>,
    initiator: bool,
    enabled: bool,
    properties: bool,
    assembler: SysEx7Assembler<16384>,
    property: PropertyExchangeAssembler<1024, 32768>,
    definition: Option<DtDefinitionDto>,
    pending: Option<(u8, DtDefinitionDto)>,
    next_request: u8,
}
impl NativeMidiCi {
    pub fn development(muid: u32, initiator: bool) -> Result<Self, ApiError> {
        if muid >= 0x0fffff00 {
            return Err(api_error!(MidiCiMuidReserved, "MUID is reserved; generate another random identifier"; muid: muid));
        }
        Ok(Self {
            muid: Muid::new(muid)?,
            peer: None,
            initiator,
            enabled: false,
            properties: false,
            assembler: Default::default(),
            property: Default::default(),
            definition: None,
            pending: None,
            next_request: 0,
        })
    }
    pub fn begin(&self) -> Result<Vec<u8>, ApiError> {
        wire(
            self.discovery(CiDiscoveryKind::Inquiry, BROADCAST_MUID, 0)
                .encode()?
                .bytes(),
        )
    }
    fn discovery(&self, kind: CiDiscoveryKind, destination: Muid, path: u8) -> CiDiscovery {
        CiDiscovery {
            kind,
            device_id: 0x7f,
            source: self.muid,
            destination,
            manufacturer: [0x7d, 0, 0],
            family: [0x4a, 0],
            model: [1, 0],
            software_version: [1, 0, 0, 0],
            capability_flags: 0x0c,
            maximum_sysex_size: 16384,
            output_path_id: path,
            function_block: if kind == CiDiscoveryKind::Reply {
                Some(0x7f)
            } else {
                None
            },
        }
    }
    fn profile(&self, operation: ProfileOperation) -> Result<Vec<u8>, ApiError> {
        let inquiry = operation == ProfileOperation::Inquiry;
        let channels = if inquiry
            || matches!(
                operation,
                ProfileOperation::SetOff | ProfileOperation::DisabledReport
            ) {
            0
        } else {
            16
        };
        wire(
            CiProfileMessage {
                operation,
                device_id: 0x7f,
                source: self.muid,
                destination: self.peer.ok_or_else(|| api_error!(MidiCiPeerUnknown, "MIDI-CI peer is unknown"))?,
                profile: if inquiry {
                    None
                } else {
                    Some(ProfileId::new(PRIVATE_PROFILE)?)
                },
                channels,
            }
            .encode()?
            .bytes(),
        )
    }
    fn capabilities(&self, reply: bool) -> Result<Vec<u8>, ApiError> {
        wire(
            CiPropertyCapabilities {
                reply,
                source: self.muid,
                destination: self.peer.ok_or_else(|| api_error!(MidiCiPeerUnknown, "MIDI-CI peer is unknown"))?,
                maximum_simultaneous_requests: 1,
                property_exchange_major: 0,
                property_exchange_minor: 0,
            }
            .encode()?
            .bytes(),
        )
    }
    fn validate_peer(&self, source: Muid, destination: Muid) -> Result<(), ApiError> {
        if Some(source) != self.peer || (destination != self.muid && destination != BROADCAST_MUID)
        {
            return Err(api_error!(MidiCiPeerMismatch, "MIDI-CI message belongs to a different peer"));
        }
        Ok(())
    }
    pub fn verify_snapshot(&self, snapshot: &DtSnapshotDto) -> Result<(), ApiError> {
        if !self.enabled || !self.properties {
            return Err(api_error!(MidiCiProfileNotReady, "MIDI-CI profile is not ready"));
        }
        let snapshot = crate::validate_realtime_snapshot(snapshot.clone())?;
        let definition = self
            .definition
            .as_ref()
            .ok_or_else(|| api_error!(MidiCiDefinitionNotExchanged, "Exact definition has not been exchanged"))?;
        let agreed = DtDefinition::try_from(definition.clone())?;
        if agreed.fingerprint().sha256() != &snapshot.fingerprint.sha256 {
            return Err(api_error!(MidiCiDefinitionDiffers, "Song definition differs from the MIDI-CI agreement"));
        }
        Ok(())
    }
    pub fn send_definition(&mut self, definition: DtDefinitionDto) -> Result<Vec<u8>, ApiError> {
        const NOT_READY: &str = "MIDI-CI is not ready for a definition request";
        if !self.initiator {
            return Err(api_error!(MidiCiDefinitionNotInitiator, NOT_READY));
        }
        if !self.enabled || !self.properties {
            return Err(api_error!(MidiCiProfileNotReady, NOT_READY));
        }
        if self.pending.is_some() {
            return Err(api_error!(MidiCiDefinitionRequestPending, NOT_READY));
        }
        DtDefinition::try_from(definition.clone())?;
        let body = serde_json::to_vec(&definition).map_err(json_reply_unwritable)?;
        if body.len() > 32768 {
            return Err(api_error!(
                MidiCiDefinitionTooLarge,
                "Temperament definition exceeds the negotiated bound";
                value: body.len(), min: 0, max: 32768
            ));
        }
        self.next_request = (self.next_request + 1) & 127;
        let header=serde_json::to_vec(&serde_json::json!({"resource":RESOURCE,"mutualEncoding":"Mcoded7","mediaType":"application/json"})).map_err(json_reply_unwritable)?;
        let count = body.len().div_ceil(1024).max(1);
        let mut result = Vec::new();
        for (index, chunk) in body.chunks(1024).enumerate() {
            let message = PropertyExchangeChunk {
                device_id: 0x7f,
                source: self.muid,
                destination: self.peer.ok_or_else(|| api_error!(MidiCiPeerUnknown, "Unknown peer"))?,
                request_id: self.next_request,
                chunk_index: index as u16 + 1,
                chunk_count: count as u16,
                header: header.clone(),
                body: chunk.to_vec(),
            }
            .encode()?;
            result.extend(wire(&message)?);
        }
        self.pending = Some((self.next_request, definition));
        Ok(result)
    }
    pub fn receive(&mut self, input: &[u8]) -> Result<MidiCiResult, ApiError> {
        const MALFORMED: &str = "Malformed MIDI-CI UMP stream";
        if input.len() > 65536 {
            return Err(api_error!(MidiCiStreamTooLarge, MALFORMED; value: input.len(), min: 0, max: 65536));
        }
        if input.len() % 8 != 0 {
            return Err(api_error!(MidiCiStreamMisaligned, MALFORMED; length: input.len()));
        }
        let mut result = MidiCiResult::default();
        for bytes in input.chunks_exact(8) {
            let packet = UmpPacket::new64(
                u32::from_be_bytes(bytes[..4].try_into().unwrap()),
                u32::from_be_bytes(bytes[4..].try_into().unwrap()),
            );
            if let Some(message) = self.assembler.ingest(packet)? {
                self.message(&message, &mut result)?;
            }
        }
        result.profile_enabled = self.enabled && self.properties;
        Ok(result)
    }
    fn message(&mut self, bytes: &[u8], result: &mut MidiCiResult) -> Result<(), ApiError> {
        let address = ci_address(bytes)?;
        if address.destination != self.muid && address.destination != BROADCAST_MUID {
            return Ok(());
        }
        if address.version != 2 {
            result
                .outgoing
                .push(wire(ci_nak(self.muid, bytes, 2)?.bytes())?);
            return Ok(());
        }
        if address.device_id != 0x7f {
            result
                .outgoing
                .push(wire(ci_nak(self.muid, bytes, 3)?.bytes())?);
            return Ok(());
        }
        match bytes[4] {
            0x70 | 0x71 => {
                let discovery = CiDiscovery::decode(bytes)?;
                if discovery.source == self.muid {
                    result.outgoing.push(wire(
                        ci_invalidate_muid(self.muid, self.muid)?
                            .bytes(),
                    )?);
                    result.restart_required = true;
                    self.enabled = false;
                    return Ok(());
                }
                if discovery.kind == CiDiscoveryKind::Reply && discovery.destination != self.muid {
                    return Err(api_error!(MidiCiDiscoveryOtherInitiator, "Discovery reply is for another initiator"));
                }
                if self.peer.is_some_and(|peer| peer != discovery.source) {
                    return Err(api_error!(MidiCiPeerSecond, "Only one phone is supported"));
                }
                self.peer = Some(discovery.source);
                if discovery.capability_flags & 0x0c != 0x0c {
                    return Err(api_error!(
                        MidiCiPeerCapabilitiesMissing,
                        "The peer does not support required Profile and Property Exchange";
                        capability_flags: discovery.capability_flags
                    ));
                }
                if discovery.kind == CiDiscoveryKind::Inquiry {
                    result.outgoing.push(wire(
                        self.discovery(
                            CiDiscoveryKind::Reply,
                            discovery.source,
                            discovery.output_path_id,
                        )
                        .encode()?
                        .bytes(),
                    )?);
                } else if self.initiator {
                    result
                        .outgoing
                        .push(self.profile(ProfileOperation::Inquiry)?);
                    result.outgoing.push(self.capabilities(false)?);
                }
            }
            0x20 => {
                let inquiry = CiProfileMessage::decode(bytes)?;
                self.validate_peer(inquiry.source, inquiry.destination)?;
                let profile = ProfileId::new(PRIVATE_PROFILE)?;
                let reply = CiProfileInquiryReply {
                    device_id: 0x7f,
                    source: self.muid,
                    destination: inquiry.source,
                    enabled: if self.enabled { vec![profile] } else { vec![] },
                    disabled: if self.enabled { vec![] } else { vec![profile] },
                };
                result.outgoing.push(wire(&reply.encode()?)?);
            }
            0x21 => {
                let reply = CiProfileInquiryReply::decode(bytes)?;
                self.validate_peer(reply.source, reply.destination)?;
                let profile = ProfileId::new(PRIVATE_PROFILE)?;
                if !reply.enabled.contains(&profile) && !reply.disabled.contains(&profile) {
                    return Err(api_error!(MidiCiProfileUnsupportedByPeer, "Peer does not support the private MeloPresto profile"));
                }
                result.outgoing.push(self.profile(ProfileOperation::SetOn)?);
            }
            0x22 | 0x23 | 0x24 | 0x25 => {
                let message = CiProfileMessage::decode(bytes)?;
                self.validate_peer(message.source, message.destination)?;
                if message.profile != Some(ProfileId::new(PRIVATE_PROFILE)?) {
                    result
                        .outgoing
                        .push(wire(ci_nak(self.muid, bytes, 4)?.bytes())?);
                    return Ok(());
                }
                self.enabled = matches!(
                    message.operation,
                    ProfileOperation::SetOn | ProfileOperation::EnabledReport
                );
                if !self.enabled {
                    self.definition = None;
                    self.pending = None;
                }
                if matches!(
                    message.operation,
                    ProfileOperation::SetOn | ProfileOperation::SetOff
                ) {
                    result.outgoing.push(self.profile(if self.enabled {
                        ProfileOperation::EnabledReport
                    } else {
                        ProfileOperation::DisabledReport
                    })?);
                }
            }
            0x30 | 0x31 => {
                let capabilities = CiPropertyCapabilities::decode(bytes)?;
                self.validate_peer(capabilities.source, capabilities.destination)?;
                if capabilities.property_exchange_major != 0 {
                    return Err(api_error!(
                        MidiCiPropertyExchangeVersionUnsupported,
                        "Unsupported Property Exchange major version";
                        value: capabilities.property_exchange_major
                    ));
                }
                self.properties = true;
                if !capabilities.reply {
                    result.outgoing.push(self.capabilities(true)?);
                }
            }
            0x36 => {
                if !self.enabled || !self.properties {
                    return Err(api_error!(MidiCiDefinitionBeforeProfile, "Profile must be enabled before its definition"));
                }
                let chunk = PropertyExchangeChunk::decode(bytes)?;
                self.validate_peer(chunk.source, chunk.destination)?;
                let request_id = chunk.request_id;
                if let Some(complete) = self.property.ingest(chunk)? {
                    let header: serde_json::Value = serde_json::from_slice(complete.header())
                        .map_err(|e| json_unreadable(ApiErrorCode::MidiCiHeaderUnreadable, &e, e.to_string()))?;
                    const UNSUPPORTED: &str = "Unsupported definition resource or encoding";
                    if header["resource"] != RESOURCE {
                        return Err(api_error!(MidiCiResourceUnsupported, UNSUPPORTED));
                    }
                    if header["mutualEncoding"] != "Mcoded7" {
                        return Err(api_error!(MidiCiEncodingUnsupported, UNSUPPORTED));
                    }
                    let definition: DtDefinitionDto = serde_json::from_slice(complete.body())
                        .map_err(|e| json_unreadable(ApiErrorCode::MidiCiDefinitionUnreadable, &e, e.to_string()))?;
                    DtDefinition::try_from(definition.clone())?;
                    self.definition = Some(definition.clone());
                    result.definition = Some(definition);
                    let reply = PropertyExchangeChunk {
                        device_id: 0x7f,
                        source: self.muid,
                        destination: self.peer.ok_or_else(|| api_error!(MidiCiPeerUnknown, "Unknown peer"))?,
                        request_id,
                        chunk_index: 1,
                        chunk_count: 1,
                        header: b"{\"status\":200}".to_vec(),
                        body: vec![],
                    };
                    result
                        .outgoing
                        .push(wire(&reply.encode_set_reply()?)?);
                }
            }
            0x37 => {
                let reply = PropertyExchangeChunk::decode_set_reply(bytes)?;
                self.validate_peer(reply.source, reply.destination)?;
                let (request, definition) = self
                    .pending
                    .as_ref()
                    .ok_or_else(|| api_error!(MidiCiAcknowledgementUnsolicited, "Unsolicited definition acknowledgement"))?;
                let header: serde_json::Value = serde_json::from_slice(&reply.header)
                    .map_err(|e| json_unreadable(ApiErrorCode::MidiCiHeaderUnreadable, &e, e.to_string()))?;
                const FAILED: &str = "Definition exchange failed or acknowledgement is stale";
                if reply.request_id != *request {
                    return Err(api_error!(MidiCiAcknowledgementStale, FAILED));
                }
                if header["status"] != 200 {
                    return Err(api_error!(MidiCiAcknowledgementRefused, FAILED; status: header["status"].clone()));
                }
                if reply.chunk_count != 1 || reply.chunk_index != 1 {
                    return Err(api_error!(MidiCiAcknowledgementNotSingleChunk, FAILED));
                }
                self.definition = Some(definition.clone());
                self.pending = None;
                result.definition_acknowledged = true;
            }
            0x7e => {
                if ci_invalidated_muid(bytes)? == self.muid {
                    self.enabled = false;
                    self.properties = false;
                    self.definition = None;
                    self.pending = None;
                    result.restart_required = true;
                }
            }
            0x7f => {
                self.enabled = false;
                result.diagnostic = Some(format!(
                    "MIDI-CI request rejected (status {})",
                    bytes.get(15).copied().unwrap_or(0)
                ));
            }
            _ => result
                .outgoing
                .push(wire(ci_nak(self.muid, bytes, 1)?.bytes())?),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (NativeMidiCi, NativeMidiCi) {
        let mut host = NativeMidiCi::development(123, true).unwrap();
        let mut phone = NativeMidiCi::development(456, false).unwrap();
        let mut queue = std::collections::VecDeque::from([(false, host.begin().unwrap())]);
        let mut count = 0;
        while let Some((to_host, bytes)) = queue.pop_front() {
            count += 1;
            assert!(count < 20);
            let reply = if to_host {
                host.receive(&bytes)
            } else {
                phone.receive(&bytes)
            }
            .unwrap();
            for packet in reply.outgoing {
                queue.push_back((!to_host, packet));
            }
        }
        assert!(host.enabled && host.properties && phone.enabled && phone.properties);
        (host, phone)
    }
    #[test]
    fn real_profile_and_property_exchange_gate_the_exact_snapshot() {
        let snapshot = crate::syntonic_realtime_snapshot(
            crate::DtTuningDto {
                period_cents: 1200.0,
                generator_cents: 700.0,
                reference_tone_hz: 293.6647679174076,
                tone_diamond_x: 0.0,
                tone_diamond_y: 0.0,
            },
            1,
            11,
        )
        .unwrap();
        let (mut host, mut phone) = pair();
        assert!(host.verify_snapshot(&snapshot).is_err());
        assert!(phone.verify_snapshot(&snapshot).is_err());
        let bytes = host.send_definition(snapshot.definition.clone()).unwrap();
        let reply = phone.receive(&bytes).unwrap();
        assert_eq!(reply.definition, Some(snapshot.definition.clone()));
        assert_eq!(reply.outgoing.len(), 1);
        assert!(
            host.receive(&reply.outgoing[0])
                .unwrap()
                .definition_acknowledged
        );
        host.verify_snapshot(&snapshot).unwrap();
        phone.verify_snapshot(&snapshot).unwrap();
        let different = crate::realtime_export_conformance_snapshot(1, true).unwrap();
        assert!(phone.verify_snapshot(&(&different).into()).is_err());
    }
    #[test]
    fn reserved_identity_and_unprepared_definition_fail() {
        assert_eq!(
            NativeMidiCi::development(0x0fffffff, true).err().unwrap().code_text(),
            "midi.ci_muid.reserved"
        );
        let mut host = NativeMidiCi::development(5, true).unwrap();
        let definition: DtDefinitionDto = crate::realtime_export_conformance_snapshot(1, false)
            .unwrap()
            .definition()
            .into();
        assert_eq!(
            host.send_definition(definition).unwrap_err().code_text(),
            "midi.ci_profile.not_ready"
        );
    }
}
