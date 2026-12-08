// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The Network MIDI 2.0 initiator shared by the live Jammer and the Score
//! conformance fixture. Musical identities and MIDI-CI belong to the Kernel.

use melo_api::{DtSnapshotDto, ExportEventDto, MidiSysex8Decoder, NativeMidi2Port, NativeMidiCi};
use std::collections::{BTreeMap, VecDeque};
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SNAPSHOT_TAG: &[u8] = b"melo-score-snapshot-v1\0";
const READY_TAG: &[u8] = b"melo-score-ready-v1";

#[derive(PartialEq, Eq, Copy, Clone, Debug)]
pub enum ScorePhase {
    Inviting,
    Discovering,
    Definition,
    Staff,
    Ready,
}

fn append_command(datagram: &mut Vec<u8>, code: u8, data: u16, payload: &[u8]) -> Result<()> {
    if payload.len() % 4 != 0 || payload.len() > 1020 {
        return Err("invalid Network MIDI command payload".into());
    }
    datagram.extend([code, (payload.len() / 4) as u8]);
    datagram.extend(data.to_be_bytes());
    datagram.extend(payload);
    Ok(())
}

pub struct ScoreLink {
    snapshot: DtSnapshotDto,
    phase: ScorePhase,
    since: Instant,
    last_received: Instant,
    pending: BTreeMap<u16, Vec<u8>>,
    gap_since: Option<Instant>,
    port: NativeMidi2Port,
    socket: UdpSocket,
    tx_next: u16,
    rx_next: u16,
    tx_history: VecDeque<(u16, Vec<u8>)>,
    ci: NativeMidiCi,
    ready_decoder: MidiSysex8Decoder,
    connected: bool,
    profile_enabled: bool,
    definition_acknowledged: bool,
    ready: bool,
    last_sent: Instant,
    sent_packets: usize,
    received_packets: usize,
}

impl ScoreLink {
    pub fn connect(address: SocketAddr, snapshot: DtSnapshotDto) -> Result<Self> {
        let local = if address.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = UdpSocket::bind(local)?;
        socket.connect(address)?;
        socket.set_nonblocking(true)?;
        // A fresh 28-bit MIDI-CI MUID on each connection; the private
        // development profile and device/group match the native Score receiver.
        let port = socket.local_addr()?.port();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .subsec_nanos();
        let muid = 1 + ((nonce ^ u32::from(port)) % 0x0fff_fefe);
        let mut link = Self {
            snapshot: melo_api::validate_realtime_snapshot(snapshot)?,
            phase: ScorePhase::Inviting,
            since: Instant::now(),
            last_received: Instant::now(),
            pending: BTreeMap::new(),
            gap_since: None,
            port: NativeMidi2Port::new(None, true, 0x7f, 0, 96)?,
            socket,
            tx_next: 0,
            rx_next: 0,
            tx_history: VecDeque::new(),
            ci: NativeMidiCi::development(muid, true)?,
            ready_decoder: MidiSysex8Decoder::default(),
            connected: false,
            profile_enabled: false,
            definition_acknowledged: false,
            ready: false,
            last_sent: Instant::now(),
            sent_packets: 0,
            received_packets: 0,
        };
        link.invite()?;
        Ok(link)
    }

    pub fn phase(&self) -> ScorePhase {
        self.phase
    }

    pub fn packet_counts(&self) -> (usize, usize) {
        (self.sent_packets, self.received_packets)
    }

    pub fn send_event(&mut self, event: ExportEventDto) -> Result<()> {
        if self.phase != ScorePhase::Ready {
            return Err("Score has not confirmed the selected staff".into());
        }
        let encoded = self.port.encode(event)?.concat();
        self.stream(&encoded)
    }

    pub fn close(&mut self) -> Result<()> {
        self.command(0xf0, 0x0100, &[])
    }

    fn command(&mut self, code: u8, data: u16, payload: &[u8]) -> Result<()> {
        let mut datagram = b"MIDI".to_vec();
        append_command(&mut datagram, code, data, payload)?;
        self.socket.send(&datagram)?;
        self.last_sent = Instant::now();
        Ok(())
    }

    fn invite(&mut self) -> Result<()> {
        let name = b"MeloPresto Jammer";
        let instance = b"Jammer";
        let name_words = name.len().div_ceil(4);
        let mut payload = vec![0; (name_words + instance.len().div_ceil(4)) * 4];
        payload[..name.len()].copy_from_slice(name);
        payload[name_words * 4..name_words * 4 + instance.len()].copy_from_slice(instance);
        self.command(0x01, (name_words as u16) << 8, &payload)
    }

    fn ump(&mut self, payload: &[u8]) -> Result<()> {
        if payload.len() > 256 || payload.len() % 4 != 0 {
            return Err("UMP packet exceeds one Network MIDI command".into());
        }
        let mut datagram = b"MIDI".to_vec();
        for (sequence, prior) in &self.tx_history {
            append_command(&mut datagram, 0xff, *sequence, prior)?;
        }
        append_command(&mut datagram, 0xff, self.tx_next, payload)?;
        self.socket.send(&datagram)?;
        self.tx_history.push_back((self.tx_next, payload.to_vec()));
        if self.tx_history.len() > 2 {
            self.tx_history.pop_front();
        }
        self.tx_next = self.tx_next.wrapping_add(1);
        self.last_sent = Instant::now();
        if !payload.is_empty() {
            self.sent_packets += 1;
        }
        Ok(())
    }

    fn stream(&mut self, stream: &[u8]) -> Result<()> {
        let mut start = 0;
        let mut offset = 0;
        while offset < stream.len() {
            let size = match stream[offset] >> 4 {
                3 | 4 => 8,
                5 => 16,
                _ => return Err("unsupported UMP message".into()),
            };
            if offset + size > stream.len() {
                return Err("truncated UMP message".into());
            }
            if offset + size - start > 256 {
                self.ump(&stream[start..offset])?;
                start = offset;
            }
            offset += size;
        }
        if offset > start {
            self.ump(&stream[start..offset])?;
        }
        Ok(())
    }

    fn receive_ump(&mut self, payload: &[u8]) -> Result<()> {
        if payload.is_empty() {
            return Ok(());
        }
        self.received_packets += 1;
        match payload[0] >> 4 {
            3 => {
                let result = self.ci.receive(payload)?;
                self.profile_enabled |= result.profile_enabled;
                self.definition_acknowledged |= result.definition_acknowledged;
                if result.restart_required {
                    return Err("MIDI-CI requested a new Score connection".into());
                }
                for reply in result.outgoing {
                    self.stream(&reply)?;
                }
            }
            5 => {
                for bytes in self.ready_decoder.receive(payload)? {
                    if bytes == READY_TAG {
                        if self.phase != ScorePhase::Staff {
                            return Err("unexpected staff confirmation from Score".into());
                        }
                        self.ready = true;
                    } else {
                        return Err("unexpected Score SysEx8 response".into());
                    }
                }
            }
            _ => return Err("unexpected Score UMP response".into()),
        }
        Ok(())
    }

    /// Nonblocking. Call regularly on the transport thread, including during silence.
    pub fn poll(&mut self) -> Result<()> {
        if self.phase == ScorePhase::Inviting
            && self.last_sent.elapsed() >= Duration::from_millis(500)
        {
            self.invite()?;
        }
        if self.connected && self.last_sent.elapsed() >= Duration::from_millis(100) {
            self.ump(&[])?;
        }
        if self.connected && self.last_received.elapsed() > Duration::from_secs(2) {
            return Err("Score stopped responding. Check the Score window and reconnect.".into());
        }
        if self.phase != ScorePhase::Ready && self.since.elapsed() > Duration::from_secs(15) {
            return Err(
                "Timed out preparing Score. Check the address and the selected staff.".into(),
            );
        }
        if self
            .gap_since
            .is_some_and(|time| time.elapsed() >= Duration::from_millis(50))
        {
            return Err("Lost a Network MIDI packet from Score".into());
        }
        for _ in 0..32 {
            if !self.receive_datagram()? {
                break;
            }
            let next = match self.phase {
                ScorePhase::Inviting if self.connected => {
                    self.stream(&self.ci.begin()?)?;
                    ScorePhase::Discovering
                }
                ScorePhase::Discovering if self.profile_enabled => {
                    let bytes = self.ci.send_definition(self.snapshot.definition.clone())?;
                    self.stream(&bytes)?;
                    ScorePhase::Definition
                }
                ScorePhase::Definition if self.definition_acknowledged => {
                    let mut tagged = SNAPSHOT_TAG.to_vec();
                    tagged.extend(serde_json::to_vec(&self.snapshot)?);
                    self.stream(&melo_api::sysex8_encode_bytes(&tagged, 0, 0)?.concat())?;
                    ScorePhase::Staff
                }
                ScorePhase::Staff if self.ready => {
                    self.port.prepare(self.snapshot.clone())?;
                    ScorePhase::Ready
                }
                phase => phase,
            };
            if next != self.phase {
                self.since = Instant::now();
                self.phase = next;
            }
        }
        Ok(())
    }

    fn receive_datagram(&mut self) -> Result<bool> {
        let mut datagram = [0u8; 1400];
        let size = match self.socket.recv(&mut datagram) {
            Ok(size) => size,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                return Ok(false)
            }
            Err(error) => return Err(error.into()),
        };
        if size < 8 || &datagram[..4] != b"MIDI" {
            return Err("malformed Network MIDI datagram from Score".into());
        }
        self.last_received = Instant::now();
        let mut offset = 4;
        while offset < size {
            if offset + 4 > size {
                return Err("truncated Network MIDI command".into());
            }
            let code = datagram[offset];
            let length = usize::from(datagram[offset + 1]) * 4;
            let sequence = u16::from_be_bytes([datagram[offset + 2], datagram[offset + 3]]);
            if offset + 4 + length > size {
                return Err("truncated Network MIDI payload".into());
            }
            let payload = datagram[offset + 4..offset + 4 + length].to_vec();
            offset += 4 + length;
            match code {
                0x10 => self.connected = true,
                0xff if sequence.wrapping_sub(self.rx_next) >= 0x8000 => {}
                0xff => {
                    if sequence.wrapping_sub(self.rx_next) > 256 {
                        return Err("Network MIDI receive window exceeded".into());
                    }
                    if let Some(prior) = self.pending.insert(sequence, payload.clone()) {
                        if prior != payload {
                            return Err("Conflicting Network MIDI retransmission".into());
                        }
                    }
                    while let Some(next) = self.pending.remove(&self.rx_next) {
                        self.rx_next = self.rx_next.wrapping_add(1);
                        self.receive_ump(&next)?;
                    }
                    if self.pending.is_empty() {
                        self.gap_since = None;
                    } else {
                        self.gap_since.get_or_insert_with(Instant::now);
                    }
                }
                0xf0 => return Err("Score refused or closed the native session".into()),
                0x82 | 0x83 => return Err("Score reset the native session".into()),
                _ => {}
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use melo_api::{ExportEventKindDto, LatticePointDto, NativeMidiEventDto, SoundingPitchDto};
    use std::thread;

    fn snapshot() -> DtSnapshotDto {
        (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into()
    }

    fn attack(sequence: u64, n_per: i32, n_gen: i32) -> ExportEventDto {
        ExportEventDto {
            sequence,
            kind: ExportEventKindDto::NoteStart,
            voice_token: Some(sequence),
            lattice: Some(LatticePointDto {
                nPer: n_per,
                nGen: n_gen,
            }),
            sounding_pitch: Some(SoundingPitchDto {
                frequency_hz: 293.6647679174076,
            }),
            strength: Some(0.6),
            expression: None,
            snapshot_revision: 1,
        }
    }

    #[test]
    fn score_requires_staff_confirmation_and_keeps_two_voices_at_one_pitch() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let mut sender = ScoreLink::connect(server.local_addr().unwrap(), snapshot()).unwrap();
        assert!(sender.send_event(attack(10, 0, 0)).is_err());
        let mut receiver = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
        let mut ci = NativeMidiCi::development(0x123456, false).unwrap();
        let mut state = MidiSysex8Decoder::default();
        let mut rx_next = 0u16;
        let mut tx_next = 0u16;
        let mut received = vec![];
        let mut sent = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while received.len() != 4 {
            assert!(
                Instant::now() < deadline,
                "Timed out in {:?}",
                sender.phase()
            );
            sender.poll().unwrap();
            if sender.phase() == ScorePhase::Ready && !sent {
                sent = true;
                // Distinct lattice coordinates coinciding exactly in 12-EDO.
                let first = attack(10, 0, 0);
                let second = attack(11, 7, -12);
                for event in [
                    first,
                    second,
                    ExportEventDto {
                        sequence: 12,
                        kind: ExportEventKindDto::NoteEnd,
                        ..second
                    },
                    ExportEventDto {
                        sequence: 13,
                        kind: ExportEventKindDto::NoteEnd,
                        ..first
                    },
                ] {
                    sender.send_event(event).unwrap();
                }
            }
            let mut packet = [0u8; 1400];
            let (count, peer) = match server.recv_from(&mut packet) {
                Ok(received) => received,
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(err) => panic!("{err}"),
            };
            assert_eq!(&packet[..4], b"MIDI");
            let mut input = &packet[4..count];
            while !input.is_empty() {
                let (code, words, sequence) =
                    (input[0], input[1], u16::from_be_bytes([input[2], input[3]]));
                let end = 4 + usize::from(words) * 4;
                let mut payload = &input[4..end];
                input = &input[end..];
                if code == 1 {
                    let mut accepted = b"MIDI".to_vec();
                    append_command(&mut accepted, 0x10, 0, &[]).unwrap();
                    server.send_to(&accepted, peer).unwrap();
                    continue;
                }
                assert_eq!(code, 0xff);
                if sequence != rx_next {
                    continue;
                }
                rx_next = rx_next.wrapping_add(1);
                let mut outgoing = vec![];
                while !payload.is_empty() {
                    let size = match payload[0] >> 4 {
                        3 | 4 => 8,
                        5 => 16,
                        _ => panic!("non-native UMP"),
                    };
                    let (msg, remaining) = payload.split_at(size);
                    payload = remaining;
                    if msg[0] >> 4 == 3 {
                        outgoing.extend(ci.receive(msg).unwrap().outgoing);
                    } else if sender.phase() == ScorePhase::Staff {
                        for bytes in state.receive(msg).unwrap() {
                            let actual: DtSnapshotDto =
                                serde_json::from_slice(bytes.strip_prefix(SNAPSHOT_TAG).unwrap())
                                    .unwrap();
                            ci.verify_snapshot(&actual).unwrap();
                            assert_eq!(actual, snapshot());
                            receiver.prepare(actual).unwrap();
                            assert!(sender.send_event(attack(10, 0, 0)).is_err());
                            outgoing
                                .extend(melo_api::sysex8_encode_bytes(READY_TAG, 0, 0).unwrap());
                        }
                    } else {
                        let mut events = vec![NativeMidiEventDto::NoteOff { voice: 0 }; 2];
                        let n = receiver.receive(msg, &mut events).unwrap();
                        received.extend(events.into_iter().take(n));
                    }
                }
                for reply in outgoing {
                    let mut response = b"MIDI".to_vec();
                    append_command(&mut response, 0xff, tx_next, &reply).unwrap();
                    tx_next = tx_next.wrapping_add(1);
                    server.send_to(&response, peer).unwrap();
                }
            }
        }
        let events = serde_json::to_value(received).unwrap();
        assert_eq!(
            (events[0]["n_per"].as_i64(), events[0]["n_gen"].as_i64()),
            (Some(0), Some(0))
        );
        assert_eq!(
            (events[1]["n_per"].as_i64(), events[1]["n_gen"].as_i64()),
            (Some(7), Some(-12))
        );
        assert_ne!(events[0]["voice"], events[1]["voice"]);
        assert_eq!(events[2]["voice"], events[1]["voice"]);
        assert_eq!(events[3]["voice"], events[0]["voice"]);
    }
}
