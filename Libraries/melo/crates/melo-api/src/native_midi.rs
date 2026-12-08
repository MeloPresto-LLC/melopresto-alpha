// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Portable adoption boundary over the existing native MIDI codecs.
use crate::error::{api_error, ApiError};
use crate::{
    DtSnapshot, DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto,
    ExportLatticePoint, ExpressionSnapshotDto, SoundingPitch, VoiceId,
};
use melo_midi::{
    MidiError, NativeMidi2Encoder, NativeMidi2ReferenceReceiver, OrganizationIdentity,
    ReceiverCommit, UmpPacket,
};
use serde::Serialize;

fn bytes(packet: UmpPacket) -> Vec<u8> {
    packet
        .words()
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect()
}
/// One event that [`NativeMidi2Port::receive`] passes on, in MeloPresto's
/// own terms. Every kind is `Copy` and holds no memory, so a caller that
/// renders sound keeps an array of them and lets each call write into it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NativeMidiEventDto {
    /// A note start: the voice the link gave it, its lattice position, its
    /// frequency in hertz and the revision of the tuning state it sounds in.
    NoteOn {
        voice: u16,
        n_per: i32,
        n_gen: i32,
        frequency_hz: f64,
        state_revision: u64,
    },
    /// The end of the note that sounds on `voice`.
    NoteOff {
        voice: u16,
    },
    /// A new tuning of the stated state: its revision, the sequence from
    /// which it takes effect, and its five numbers (period, generator,
    /// Reference Pitch, Tone Diamond x and y). The whole stated state after
    /// the call is [`NativeMidi2Port::snapshot`].
    Tuning {
        state_revision: u64,
        effective_sequence: u64,
        tuning: DtTuningDto,
    },
    /// A new expression under the tuning state of `state_revision`: arousal,
    /// Blue Axis position, motion vibrato intensity and tremolo intensity.
    Expression {
        state_revision: u64,
        expression: ExpressionSnapshotDto,
    },
}

/// Why [`NativeMidi2Port::receive`] refused a call. Building one asks for no
/// memory; `ApiError::from` gives the code, fields and message of the
/// refusal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NativeMidiReceiveError {
    /// The port was not prepared.
    NotPrepared,
    /// The prepared state is missing.
    StateMissing,
    /// The packet at an offset is neither MIDI 2.0 channel voice nor SysEx8.
    UmpTypeUnsupported { message_type: u8 },
    /// The input ends inside the packet that starts at `offset`.
    UmpTruncated { offset: usize },
    /// The codec refused a packet.
    Codec(MidiError),
    /// A committed note start names a voice the receiver does not hold.
    ReceiverVoiceMissing { voice: u16 },
    /// A committed event found no tuning in the receiver.
    ReceiverTuningMissing,
    /// The input holds `needed` events and the caller's storage holds
    /// `capacity`. Nothing of the call was committed.
    StorageFull { needed: usize, capacity: usize },
}

impl From<MidiError> for NativeMidiReceiveError {
    fn from(error: MidiError) -> Self {
        Self::Codec(error)
    }
}

impl From<NativeMidiReceiveError> for ApiError {
    fn from(error: NativeMidiReceiveError) -> Self {
        use NativeMidiReceiveError as E;
        match error {
            E::NotPrepared => api_error!(MidiNativePortNotPrepared, "Native MIDI state not prepared"),
            E::StateMissing => api_error!(MidiNativePortStateMissing, "Missing prepared state"),
            E::UmpTypeUnsupported { message_type } => api_error!(
                MidiUmpTypeUnsupported,
                "Native MIDI receiver expected MIDI 2 channel voice or SysEx8";
                message_type: message_type
            ),
            E::UmpTruncated { offset } => api_error!(MidiUmpTruncated, "Truncated UMP"; offset: offset),
            E::Codec(error) => error.into(),
            E::ReceiverVoiceMissing { voice } => {
                api_error!(MidiNativeReceiverVoiceMissing, "Missing committed voice"; voice: voice)
            }
            E::ReceiverTuningMissing => api_error!(MidiNativeReceiverTuningMissing, "Missing tuning"),
            E::StorageFull { capacity, .. } => MidiError::QueueFull { max: capacity }.into(),
        }
    }
}

impl std::fmt::Display for NativeMidiReceiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPrepared => f.write_str("the native MIDI port was not prepared"),
            Self::StateMissing => f.write_str("the prepared state is missing"),
            Self::UmpTypeUnsupported { .. } => {
                f.write_str("a packet is neither MIDI 2.0 channel voice nor SysEx8")
            }
            Self::UmpTruncated { .. } => f.write_str("the input ends inside a packet"),
            Self::Codec(error) => error.fmt(f),
            Self::ReceiverVoiceMissing { .. } => f.write_str("a committed note start has no voice"),
            Self::ReceiverTuningMissing => f.write_str("a committed event found no tuning"),
            Self::StorageFull { .. } => f.write_str("the input holds more events than the storage"),
        }
    }
}

impl std::error::Error for NativeMidiReceiveError {}

/// The length in 32-bit words of the packet whose first byte is `first`.
fn packet_words(first: u8) -> Result<usize, NativeMidiReceiveError> {
    match first >> 4 {
        4 => Ok(2),
        5 => Ok(4),
        message_type => Err(NativeMidiReceiveError::UmpTypeUnsupported { message_type }),
    }
}

/// Refuses input that does not divide into whole MIDI 2.0 channel voice and
/// SysEx8 packets, before any packet is read. Asks for no memory.
fn check_framing(input: &[u8]) -> Result<(), NativeMidiReceiveError> {
    let mut offset = 0;
    while offset < input.len() {
        let words = packet_words(input[offset])?;
        if offset + words * 4 > input.len() {
            return Err(NativeMidiReceiveError::UmpTruncated { offset });
        }
        offset += words * 4;
    }
    Ok(())
}

/// The packets of input that [`check_framing`] accepted. Asks for no memory.
fn framed_packets(input: &[u8]) -> impl Iterator<Item = UmpPacket> + '_ {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if offset >= input.len() {
            return None;
        }
        let words = if input[offset] >> 4 == 4 { 2 } else { 4 };
        let mut data = [0; 4];
        for (i, word) in input[offset..offset + words * 4].chunks_exact(4).enumerate() {
            data[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        offset += words * 4;
        Some(if words == 2 {
            UmpPacket::new64(data[0], data[1])
        } else {
            UmpPacket::new128(data)
        })
    })
}

use melo_midi::{NATIVE_RECEIVER_PAYLOAD_CAPACITY, NATIVE_VOICE_CAPACITY};
pub struct NativeMidi2Port {
    identity: OrganizationIdentity,
    device: u8,
    group: u8,
    encoder: NativeMidi2Encoder<NATIVE_VOICE_CAPACITY>,
    receiver: NativeMidi2ReferenceReceiver<NATIVE_RECEIVER_PAYLOAD_CAPACITY, NATIVE_VOICE_CAPACITY>,
    ready: bool,
    revision: u64,
    snapshot: Option<DtSnapshotDto>,
    last_sent_sequence:u64,
    sending: std::collections::BTreeSet<u64>,
}
impl NativeMidi2Port {
    pub fn voice_capacity(&self)->u32 {NATIVE_VOICE_CAPACITY as u32}
    /// A port for the link. The caller states `device`, the device byte of
    /// the native SysEx8 header (0 to 127; a receiver accepts only its own),
    /// `group`, the Universal MIDI Packet group the link uses (0 to 15), and
    /// `pitch_bend_range`, the per-note pitch-bend range in hundreds of cents
    /// that carries each note's difference from its MIDI note number.
    pub fn new(
        organization: Option<u16>,
        development: bool,
        device: u8,
        group: u8,
        pitch_bend_range: u8,
    ) -> Result<Self, ApiError> {
        let identity = if development {
            OrganizationIdentity::development()
        } else {
            OrganizationIdentity::owned(organization.ok_or(melo_midi::MidiError::OrganizationIdentityMissing)?)?
        };
        let encoder = if development {
            NativeMidi2Encoder::development(device, group, pitch_bend_range)
        } else {
            NativeMidi2Encoder::production(Some(identity), device, group, pitch_bend_range)
        }?;
        Ok(Self {
            identity,
            device,
            group,
            encoder,
            receiver: NativeMidi2ReferenceReceiver::new(identity, device)?,
            ready: false,
            revision: 0,
            snapshot: None,
            last_sent_sequence:0,
            sending: Default::default(),
        })
    }
    /// Called after MIDI-CI/profile and complete-definition exchange, before notes.
    pub fn prepare(&mut self, snapshot: DtSnapshotDto) -> Result<Vec<Vec<u8>>, ApiError> {
        let snapshot = DtSnapshot::try_from(snapshot)?;
        if !self.sending.is_empty() || self.receiver.active_voice_count() != 0 {
            return Err(api_error!(MidiNativePortVoicesActive, "Drain active native voices before preparing a new state"));
        }
        self.receiver.reconnect();
        self.receiver
            .apply_definition(snapshot.definition().clone());
        let tuning =
            melo_midi::encode_native_tuning(self.identity, self.device, self.group, &snapshot)?;
        for packet in tuning.as_slice() {
            self.receiver.ingest_sysex8(*packet)?;
        }
        self.revision = snapshot.revision();
        self.last_sent_sequence=snapshot.effective_sequence().saturating_sub(1);
        self.snapshot=Some((&snapshot).into());
        self.ready = true;
        Ok(tuning.as_slice().iter().map(|p| bytes(*p)).collect())
    }
    /// A complete same-definition tuning transaction retains existing voice
    /// slots. A definition change needs a new MIDI-CI agreement and preparation.
    pub fn update(&mut self,snapshot:DtSnapshotDto)->Result<Vec<Vec<u8>>, ApiError> {
        if !self.ready{return Err(api_error!(MidiNativePortNotPrepared, "Native MIDI profile/state not prepared"));}
        let snapshot=crate::validate_realtime_snapshot(snapshot)?;
        let prior=self.snapshot.as_ref().ok_or_else(|| api_error!(MidiNativePortStateMissing, "Missing prepared state"))?;
        if snapshot.fingerprint!=prior.fingerprint{return Err(api_error!(MidiNativePortDefinitionChanged, "Live definition change requires MIDI-CI preparation"));}
        if snapshot.revision<=self.revision || snapshot.effective_sequence<=self.last_sent_sequence || snapshot.effective_sequence<prior.effective_sequence{return Err(api_error!(MidiNativeTuningStale, "Stale native tuning transaction"));}
        let domain=DtSnapshot::try_from(snapshot.clone())?;
        let tuning=melo_midi::encode_native_tuning(self.identity,self.device,self.group,&domain)?;
        let mut receiver=self.receiver.clone();
        for packet in tuning.as_slice(){receiver.ingest_sysex8(*packet)?;}
        self.receiver=receiver;self.revision=snapshot.revision;self.last_sent_sequence=snapshot.effective_sequence;self.snapshot=Some(snapshot);
        Ok(tuning.as_slice().iter().map(|p|bytes(*p)).collect())
    }
    pub fn encode(&mut self, event: ExportEventDto) -> Result<Vec<Vec<u8>>, ApiError> {
        if !self.ready {
            return Err(api_error!(MidiNativePortNotPrepared, "Native MIDI profile/state not prepared"));
        }
        if event.snapshot_revision != self.revision {
            return Err(api_error!(MidiNativeEventRevisionStale, "Native MIDI event has stale state revision"));
        }
        if event.sequence<=self.last_sent_sequence{return Err(api_error!(MidiNativeEventSequenceStale, "Stale native event sequence"));}
        if event.kind == ExportEventKindDto::Expression {
            let expression = event.expression.ok_or_else(|| api_error!(MidiNativeEventFieldMissing, "Missing expression"; name: "expression"))?;
            let expression = crate::ExpressionSnapshot::new(
                expression.arousal,
                expression.blue_axis,
                expression.motion_vibrato_intensity,
                expression.tremolo_intensity,
            )?;
            let packets=melo_midi::encode_native_expression(
                self.identity,
                self.device,
                self.group,
                melo_midi::NativeExpressionUpdate {
                    snapshot_revision: event.snapshot_revision,
                    expression,
                },
            )
            .map(|p| p.as_slice().iter().map(|p| bytes(*p)).collect())?;
            self.last_sent_sequence=event.sequence;
            return Ok(packets);
        }
        let voice = VoiceId::new(event.voice_token.ok_or_else(|| api_error!(MidiNativeEventFieldMissing, "Missing voice"; name: "voice_token"))?).ok_or_else(|| api_error!(RealtimeVoiceTokenZero, "Zero voice"))?;
        match event.kind {
            ExportEventKindDto::NoteStart => {
                let lattice = event.lattice.ok_or_else(|| api_error!(MidiNativeEventFieldMissing, "Missing lattice identity"; name: "lattice"))?;
                crate::note_for_lattice_json(lattice.nPer, lattice.nGen)?;
                let pitch = SoundingPitch::from_frequency_hz(
                    event.sounding_pitch.ok_or_else(|| api_error!(MidiNativeEventFieldMissing, "Missing pitch"; name: "sounding_pitch"))?.frequency_hz,
                )?;
                let note = self
                    .encoder
                    .note_on(
                        voice,
                        event.sequence,
                        ExportLatticePoint::new(lattice.nPer, lattice.nGen),
                        pitch,
                        event.strength.ok_or_else(|| api_error!(MidiNativeEventFieldMissing, "Missing strength"; name: "strength"))?,
                        event.snapshot_revision,
                    )?;
                let mut result: Vec<_> =
                    note.identity.as_slice().iter().map(|p| bytes(*p)).collect();
                result.extend(note.channel_voice_packets().into_iter().map(bytes));
                self.sending.insert(event.voice_token.unwrap());
                self.last_sent_sequence=event.sequence;
                Ok(result)
            }
            ExportEventKindDto::NoteEnd => {
                let packet = self.encoder.note_off(voice)?;
                self.sending.remove(&event.voice_token.unwrap());
                self.last_sent_sequence=event.sequence;
                Ok(vec![bytes(packet)])
            }
            kind => Err(api_error!(
                MidiNativeEventKindUnsupported,
                "Use complete tuning/expression codec for this event kind";
                kind: kind
            )),
        }
    }
    /// The stated state the port holds: the prepared state with each tuning
    /// it has received since, or `None` before [`Self::prepare`].
    pub fn snapshot(&self) -> Option<&DtSnapshotDto> {
        self.snapshot.as_ref()
    }
    /// Receives MeloPresto Support messages (native MIDI 2.0 channel voice
    /// and SysEx8 packets, as big-endian bytes) and writes the events they
    /// commit into `events`, in order; returns how many it wrote.
    ///
    /// After [`Self::prepare`], a call asks for no memory on any path,
    /// refusals included, so code that renders sound calls it from its audio
    /// callback (`RT-001`, `KERN-021`). An input of `n` bytes commits at most
    /// `n / 8` events, because each event takes at least one 64-bit packet.
    /// When the input holds more events than `events` has room for, the call
    /// is refused with [`NativeMidiReceiveError::StorageFull`], which states
    /// how many it needs. A refused call commits nothing: the port is as it
    /// was before the call, and the contents of `events` mean nothing.
    ///
    /// Each kind the codec reports is passed on. A note start carries its
    /// lattice position and its frequency in hertz; a tuning carries its five
    /// numbers, its revision and its sequence, and [`Self::snapshot`] gives
    /// the whole stated state by reference; an expression carries its four
    /// values. A repeated tuning transaction commits nothing and passes on
    /// nothing.
    pub fn receive(
        &mut self,
        input: &[u8],
        events: &mut [NativeMidiEventDto],
    ) -> Result<usize, NativeMidiReceiveError> {
        if !self.ready {
            return Err(NativeMidiReceiveError::NotPrepared);
        }
        if self.snapshot.is_none() {
            return Err(NativeMidiReceiveError::StateMissing);
        }
        check_framing(input)?;
        let checkpoint = self.receiver.checkpoint();
        match self.ingest(input, events) {
            Ok((count, tuning)) if count <= events.len() => {
                if let Some(update) = tuning {
                    let snapshot = self.snapshot.as_mut().expect("checked above");
                    snapshot.revision = update.revision;
                    snapshot.effective_sequence = update.effective_sequence;
                    snapshot.tuning = update.tuning.into();
                    self.revision = update.revision;
                }
                Ok(count)
            }
            Ok((count, _)) => {
                self.receiver.restore(checkpoint);
                Err(NativeMidiReceiveError::StorageFull {
                    needed: count,
                    capacity: events.len(),
                })
            }
            Err(error) => {
                self.receiver.restore(checkpoint);
                Err(error)
            }
        }
    }
    /// Feeds every packet to the receiver and writes the committed events
    /// that fit; returns how many events the input holds and the last tuning
    /// it committed. The caller puts the receiver back on refusal.
    fn ingest(
        &mut self,
        input: &[u8],
        events: &mut [NativeMidiEventDto],
    ) -> Result<(usize, Option<melo_midi::NativeTuningUpdate>), NativeMidiReceiveError> {
        let receiver = &mut self.receiver;
        let mut count = 0;
        let mut tuning = None;
        let mut write = |event: NativeMidiEventDto, count: &mut usize| {
            if let Some(slot) = events.get_mut(*count) {
                *slot = event;
            }
            *count += 1;
        };
        for packet in framed_packets(input) {
            if packet.words()[0] >> 28 == 5 {
                match receiver.ingest_sysex8(packet)? {
                    Some(ReceiverCommit::Tuning { .. }) => {
                        let update = receiver.tuning().ok_or(NativeMidiReceiveError::ReceiverTuningMissing)?;
                        tuning = Some(update);
                        write(
                            NativeMidiEventDto::Tuning {
                                state_revision: update.revision,
                                effective_sequence: update.effective_sequence,
                                tuning: update.tuning.into(),
                            },
                            &mut count,
                        );
                    }
                    Some(ReceiverCommit::Expression) => {
                        let revision = receiver.tuning().ok_or(NativeMidiReceiveError::ReceiverTuningMissing)?.revision;
                        let expression = receiver.expression().ok_or(NativeMidiReceiveError::Codec(MidiError::IncompleteMessage))?;
                        write(
                            NativeMidiEventDto::Expression {
                                state_revision: revision,
                                expression: expression.into(),
                            },
                            &mut count,
                        );
                    }
                    _ => {}
                }
            } else {
                let message = melo_midi::decode_midi2_channel_voice(packet)?;
                let slot = (message.data & 0xffff) as u16;
                match receiver.ingest_channel_voice(packet)? {
                    ReceiverCommit::NoteStarted => {
                        let voice = receiver
                            .active_voice(slot)
                            .ok_or(NativeMidiReceiveError::ReceiverVoiceMissing { voice: slot })?;
                        let state_revision = receiver.tuning().ok_or(NativeMidiReceiveError::ReceiverTuningMissing)?.revision;
                        write(
                            NativeMidiEventDto::NoteOn {
                                voice: slot,
                                n_per: voice.lattice.n_per(),
                                n_gen: voice.lattice.n_gen(),
                                frequency_hz: voice.frequency_hz,
                                state_revision,
                            },
                            &mut count,
                        );
                    }
                    ReceiverCommit::NoteEnded => write(NativeMidiEventDto::NoteOff { voice: slot }, &mut count),
                    // A per-note pitch bend, controller or pressure travels
                    // with each note start for receivers that read MIDI note
                    // numbers; the note start already carries its frequency.
                    _ => {}
                }
            }
        }
        Ok((count, tuning))
    }
}

/// Generic SysEx8 envelope for SDK-owned non-musical session data. The caller
/// owns its organization/family/version payload and states the Universal
/// MIDI Packet `group` (0 to 15) and the SysEx8 `stream` the payload is sent
/// on; MIDI packing has one authority. A payload longer than
/// `melo_midi::SYSEX8_SESSION_PAYLOAD_CAPACITY` bytes is refused.
pub fn sysex8_encode_bytes(payload: &[u8], group: u8, stream: u8) -> Result<Vec<Vec<u8>>, ApiError> {
    melo_midi::SysEx8Packets::<{ melo_midi::SYSEX8_SESSION_PACKET_CAPACITY }>::encode(group, stream, payload)
        .map(|packets| packets.as_slice().iter().map(|p| bytes(*p)).collect())
        .map_err(ApiError::from)
}
pub struct MidiSysex8Decoder {
    assembler: melo_midi::SysEx8Assembler<{ melo_midi::SYSEX8_SESSION_PAYLOAD_CAPACITY }>,
}
impl Default for MidiSysex8Decoder {
    fn default() -> Self {
        Self {
            assembler: Default::default(),
        }
    }
}
impl MidiSysex8Decoder {
    pub fn receive(&mut self, input: &[u8]) -> Result<Vec<Vec<u8>>, ApiError> {
        let mut result = Vec::new();
        check_framing(input)?;
        for packet in framed_packets(input) {
            if let Some(payload) = self.assembler.ingest(packet)? {
                result.push(payload.bytes().to_vec());
            }
        }
        Ok(result)
    }
    pub fn reset(&mut self) {
        self.assembler.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The events one receive call passes on, in storage with room for every
    /// event the input can hold.
    fn received(port: &mut NativeMidi2Port, input: &[u8]) -> Result<Vec<NativeMidiEventDto>, ApiError> {
        let mut events = vec![NativeMidiEventDto::NoteOff { voice: 0 }; input.len() / 8];
        let count = port.receive(input, &mut events)?;
        events.truncate(count);
        Ok(events)
    }
    #[test]
    fn first_performance_event_may_be_a_state_change() {
        let mut initial:DtSnapshotDto=(&crate::realtime_export_conformance_snapshot(1,false).unwrap()).into();initial.effective_sequence=1;
        let mut sender=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();let mut receiver=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();
        sender.prepare(initial.clone()).unwrap();receiver.prepare(initial.clone()).unwrap();
        let mut tuning=initial.tuning;tuning.reference_tone_hz=400.0;
        let next=crate::captured_realtime_snapshot(initial,tuning,2,1).unwrap();
        let received=received(&mut receiver,&sender.update(next.clone()).unwrap().concat()).unwrap();
        assert!(matches!(&received[0],NativeMidiEventDto::Tuning{state_revision:2,effective_sequence,tuning} if *effective_sequence==next.effective_sequence && *tuning==next.tuning));
        assert_eq!(receiver.snapshot(),Some(&next));
        assert!(sender.update(next).is_err());
    }
    #[test]
    fn live_tuning_preserves_held_voice_ownership_and_reports_the_exact_state() {
        let mut initial:DtSnapshotDto=(&crate::realtime_export_conformance_snapshot(1,false).unwrap()).into();
        initial.effective_sequence=1;
        let mut sender=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();
        let mut receiver=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();
        sender.prepare(initial.clone()).unwrap();receiver.prepare(initial.clone()).unwrap();
        let attack=ExportEventDto{sequence:1,kind:ExportEventKindDto::NoteStart,voice_token:Some(1),lattice:Some(crate::LatticePointDto{nPer:0,nGen:0}),sounding_pitch:Some(crate::SoundingPitchDto{frequency_hz:293.66}),strength:Some(0.8),expression:None,snapshot_revision:1};
        let note=received(&mut receiver,&sender.encode(attack.clone()).unwrap().concat()).unwrap();
        let NativeMidiEventDto::NoteOn{voice,..}=note[0] else{panic!("Expected attack")};
        let mut next=initial.clone();next.revision=2;next.effective_sequence=2;next.tuning.reference_tone_hz*=2.0;
        let packets=sender.update(next.clone()).unwrap().concat();
        let states=received(&mut receiver,&packets).unwrap();
        assert_eq!(states.len(),1);
        let NativeMidiEventDto::Tuning{tuning,..}=&states[0] else{panic!("Expected tuning")};
        assert_eq!(*tuning,next.tuning);
        assert_eq!(receiver.snapshot(),Some(&next));
        assert_eq!(receiver.receiver.active_voice_count(),1);
        assert!(received(&mut receiver,&packets).unwrap().is_empty());
        assert!(sender.update(initial).is_err());
        assert!(sender.encode(attack.clone()).is_err());
        let release=ExportEventDto{sequence:3,kind:ExportEventKindDto::NoteEnd,snapshot_revision:2,..attack};
        let notes=received(&mut receiver,&sender.encode(release).unwrap().concat()).unwrap();
        assert!(matches!(notes[0],NativeMidiEventDto::NoteOff{voice:v} if v==voice));
        assert_eq!(receiver.receiver.active_voice_count(),0);
    }
    #[test]
    fn native_round_trip_preserves_spelling_and_note_end_between_note_starts() {
        let mut snapshot: DtSnapshotDto =
            (&crate::realtime_export_conformance_snapshot(1, false).unwrap()).into();
        snapshot.effective_sequence=1;
        let mut sender = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
        let mut receiver = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
        sender.prepare(snapshot.clone()).unwrap();
        receiver.prepare(snapshot).unwrap();
        let mut last = Vec::new();
        for (sequence, kind) in [
            (1, ExportEventKindDto::NoteStart),
            (2, ExportEventKindDto::NoteEnd),
            (3, ExportEventKindDto::NoteStart),
        ] {
            let event = ExportEventDto {
                sequence,
                kind,
                voice_token: Some(1),
                lattice: Some(crate::LatticePointDto { nPer: 0, nGen: 0 }),
                sounding_pitch: Some(crate::SoundingPitchDto {
                    frequency_hz: 293.66,
                }),
                strength: Some(0.8),
                expression: None,
                snapshot_revision: 1,
            };
            last.clear();
            for packet in sender.encode(event).unwrap() {
                last.extend(received(&mut receiver,&packet).unwrap());
            }
            assert_eq!(last.len(), 1);
        }
        assert!(matches!(
            last[0],
            NativeMidiEventDto::NoteOn {
                n_per: 0,
                n_gen: 0,
                ..
            }
        ));
    }
    #[test]
    fn reprepare_after_draining_starts_a_fresh_receive_generation() {
        let mut snapshot:DtSnapshotDto=(&crate::realtime_export_conformance_snapshot(1,false).unwrap()).into();
        snapshot.effective_sequence=1;
        let mut sender=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();
        let mut receiver=NativeMidi2Port::new(None,true,0x7f,0,96).unwrap();
        for _ in 0..2 {
            sender.prepare(snapshot.clone()).unwrap();receiver.prepare(snapshot.clone()).unwrap();
            for(sequence,kind)in[(1,ExportEventKindDto::NoteStart),(2,ExportEventKindDto::NoteEnd)] {
                let event=ExportEventDto{sequence,kind,voice_token:Some(1),lattice:Some(crate::LatticePointDto{nPer:0,nGen:0}),sounding_pitch:Some(crate::SoundingPitchDto{frequency_hz:293.66}),strength:Some(0.8),expression:None,snapshot_revision:1};
                let mut events=Vec::new();
                for packet in sender.encode(event).unwrap(){events.extend(received(&mut receiver,&packet).unwrap());}
                assert_eq!(events.len(),1);
            }
        }
    }
    #[test]
    fn the_caller_states_device_group_and_bend_range_and_a_new_snapshot_starts_at_the_first_event() {
        let port = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
        assert_eq!(port.voice_capacity() as usize, melo_midi::NATIVE_VOICE_CAPACITY);
        assert!(NativeMidi2Port::new(None, true, 0x80, 0, 96).is_err());
        assert!(NativeMidi2Port::new(None, true, 0x7f, 16, 96).is_err());
        assert!(NativeMidi2Port::new(None, true, 0x7f, 0, 0).is_err());
        let snapshot: DtSnapshotDto = (&crate::realtime_export_conformance_snapshot(1, false).unwrap()).into();
        let created = crate::create_realtime_snapshot(snapshot.definition, snapshot.tuning, 1).unwrap();
        assert_eq!(created.schema_version, melo_realtime_export::NATIVE_SCHEMA_VERSION);
        assert_eq!(created.effective_sequence, melo_realtime_export::FIRST_EFFECTIVE_SEQUENCE);
        let too_long = vec![1_u8; melo_midi::SYSEX8_SESSION_PAYLOAD_CAPACITY + 1];
        let refused = sysex8_encode_bytes(&too_long, 0, 0).unwrap_err();
        assert_eq!(refused.code_text(), "midi.queue.full");
        assert_eq!(refused.fields_json(), r#"{"max":4096}"#);
        assert_eq!(sysex8_encode_bytes(&[1, 2, 3], 2, 5).unwrap()[0][0], 0x52);
    }
    #[test]
    fn no_public_native_identity_is_invented() {
        assert_eq!(
            NativeMidi2Port::new(None, false, 0x7f, 0, 96).err().unwrap().code_text(),
            "midi.organization_identity.missing"
        );
        assert!(NativeMidi2Port::new(Some(0x7d), false, 0x7f, 0, 96).is_err());
    }
}
