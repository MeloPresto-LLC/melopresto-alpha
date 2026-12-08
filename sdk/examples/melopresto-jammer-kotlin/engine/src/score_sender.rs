// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Consumes the Jammer's existing ordered MIDI-output event ring. Only this
//! thread handles network I/O. The same audio callback keeps sounding locally.
use super::AudioSharedControl;
use melo_api::{DtSnapshotDto, ExportEventDto, ExportEventKindDto};
use melo_realtime_session::score_network::{ScoreLink, ScorePhase};
use std::collections::BTreeSet;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Status {
    phase: &'static str,
    message: String,
}

impl Status {
    fn new(phase: &'static str, message: impl Into<String>) -> Self {
        Self {
            phase,
            message: message.into(),
        }
    }

    fn json(&self) -> String {
        serde_json::json!({"state":self.phase,"message":self.message,"ready":self.phase=="ready"})
            .to_string()
    }
}

pub(super) fn error(message: impl Into<String>) -> String {
    Status::new("error", message).json()
}
pub(super) fn closed() -> String {
    Status::new("closed", "Disconnected from MeloPresto Score.").json()
}

pub(super) struct ScoreSender {
    cancel: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    worker: Option<JoinHandle<()>>,
}

impl ScoreSender {
    pub(super) fn open(
        control: Arc<AudioSharedControl>,
        address: String,
        snapshot: DtSnapshotDto,
    ) -> Result<Self, String> {
        let status = Arc::new(Mutex::new(Status::new(
            "connecting",
            "Connecting to MeloPresto Score…",
        )));
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_status = Arc::clone(&status);
        let worker = thread::Builder::new()
            .name("Jammer Score MIDI".into())
            .spawn(move || {
                let result = run(&control, &address, snapshot, &worker_cancel, &worker_status);
                control.port_active.store(false, Ordering::Release);
                if let Err(why) = result {
                    *worker_status.lock().unwrap() = Status::new("error", why);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cancel,
            status,
            worker: Some(worker),
        })
    }

    pub(super) fn failed(&self) -> bool {
        self.status.lock().unwrap().phase == "error"
    }

    pub(super) fn invalidate(&mut self, reason: &str) {
        self.stop();
        *self.status.lock().unwrap() = Status::new("error", reason);
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        // A new output can acquire the single-reader ring after this join.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub(super) fn status(&self) -> String {
        self.status.lock().unwrap().json()
    }
}

impl Drop for ScoreSender {
    fn drop(&mut self) {
        self.stop();
    }
}

// DNS resolution can outlast a view or a network connection. Never let it
// delay closing an output or moving Play back to the local instrument.
fn resolve(address: &str, cancel: &AtomicBool) -> Result<Option<SocketAddr>, String> {
    if let Ok(peer) = address.parse() {
        return Ok(Some(peer));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let host = address.to_owned();
    thread::Builder::new()
        .name("Score address".into())
        .spawn(move || {
            let result = host
                .to_socket_addrs()
                .map_err(|e| e.to_string())
                .and_then(|addresses| {
                    let all: Vec<_> = addresses.collect();
                    // The current desktop receiver listens on AnyIPv4.
                    all.iter()
                        .find(|a| a.is_ipv4())
                        .or(all.first())
                        .copied()
                        .ok_or("No address for Score".into())
                });
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cancel.load(Ordering::Acquire) {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(result) => return result.map(Some),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
            _ => return Err("Could not resolve the Score host".into()),
        }
    }
    Ok(None)
}

fn run(
    control: &AudioSharedControl,
    address: &str,
    mut snapshot: DtSnapshotDto,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<(), String> {
    let Some(peer) = resolve(address, cancel)? else {
        return Ok(());
    };
    // Read the tuning and its revision in one coherent callback publication.
    // This includes a reference change made before the destination was opened.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some((revision, state)) = control.continuous.read_stated() {
            if revision != 0 && revision == control.performance_revision.load(Ordering::Acquire) {
                snapshot.tuning = state.tuning;
                snapshot.revision = revision;
                snapshot.effective_sequence = state.effective_sequence.max(1);
                break;
            }
        }
        if Instant::now() >= deadline {
            return Err("The Jammer has no current playing state.".into());
        }
        thread::sleep(Duration::from_millis(2));
    }
    let mut voices = ScoreVoices::new(&snapshot);
    let mut link = ScoreLink::connect(peer, snapshot.clone()).map_err(|e| e.to_string())?;
    let mut previous = ScorePhase::Inviting;
    let result = (|| {
        while !cancel.load(Ordering::Acquire) {
            link.poll().map_err(|e| e.to_string())?;
            if snapshot.revision != control.performance_revision.load(Ordering::Acquire) {
                return Err(
                    "The Jammer tuning changed. Match the staff, then reconnect to Score.".into(),
                );
            }
            let phase = link.phase();
            if phase != previous {
                previous = phase;
                match phase {
                    ScorePhase::Staff => {
                        *status.lock().unwrap() = Status::new(
                            "waiting_for_staff",
                            "Waiting for Score to confirm the selected MeloPresto staff.",
                        )
                    }
                    ScorePhase::Ready => {
                        while control.port_events.pop().is_some() {}
                        control.port_events.overflow.store(false, Ordering::Release);
                        control.port_active.store(true, Ordering::Release);
                        *status.lock().unwrap() = Status::new(
                            "ready",
                            "Connected to MeloPresto Score. The selected staff is ready.",
                        );
                    }
                    _ => {}
                }
            }
            if phase == ScorePhase::Ready {
                if control.port_events.overflow.swap(false, Ordering::AcqRel) {
                    return Err("A performance event was lost. Reconnect to Score.".into());
                }
                while let Some(captured) = control.port_events.pop() {
                    voices.forward(captured.event, |event| {
                        link.send_event(event).map_err(|e| e.to_string())
                    })?;
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    })();
    control.port_active.store(false, Ordering::Release);
    let _ = link.close(); // Score resets the connection generation and active voices.
    result
}

struct ScoreVoices {
    active: BTreeSet<u64>,
    sequence: u64,
    revision: u64,
}
impl ScoreVoices {
    fn new(snapshot: &DtSnapshotDto) -> Self {
        Self {
            active: BTreeSet::new(),
            sequence: snapshot.effective_sequence.saturating_sub(1),
            revision: snapshot.revision,
        }
    }

    fn forward(
        &mut self,
        mut event: ExportEventDto,
        mut send: impl FnMut(ExportEventDto) -> Result<(), String>,
    ) -> Result<(), String> {
        if event.snapshot_revision != self.revision {
            return Err("The Jammer tuning changed during Score entry.".into());
        }
        match event.kind {
            ExportEventKindDto::NoteStart => {
                self.active
                    .insert(event.voice_token.ok_or("Missing Jammer voice token")?);
            }
            ExportEventKindDto::NoteEnd => {
                // A key may have been held before Score finished preparation.
                if !self
                    .active
                    .remove(&event.voice_token.ok_or("Missing Jammer voice token")?)
                {
                    return Ok(());
                }
            }
            ExportEventKindDto::Reset | ExportEventKindDto::Panic => {
                for voice in std::mem::take(&mut self.active) {
                    self.sequence = event.sequence.max(self.sequence + 1);
                    send(crate::stated_tuning::note_end_event(
                        self.sequence,
                        voice,
                        self.revision,
                    ))?;
                }
                return Ok(());
            }
            ExportEventKindDto::Expression => return Ok(()),
            ExportEventKindDto::Snapshot => {
                return Err("Reconnect after changing the Jammer tuning.".into())
            }
        }
        self.sequence = event.sequence.max(self.sequence + 1);
        event.sequence = self.sequence;
        send(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reset_releases_only_voices_score_received_and_retrigger_preserves_order() {
        let mut snapshot: DtSnapshotDto =
            (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into();
        snapshot.effective_sequence = 1;
        let mut voices = ScoreVoices::new(&snapshot);
        let mut events = vec![];
        let mut forward = |event| {
            voices
                .forward(event, |record| {
                    events.push(record);
                    Ok(())
                })
                .unwrap()
        };
        let base = crate::stated_tuning::note_end_event(1, 40, snapshot.revision);
        forward(base); // Held before the link became ready.
        forward(ExportEventDto {
            sequence: 2,
            kind: ExportEventKindDto::NoteStart,
            ..base
        });
        forward(ExportEventDto {
            sequence: 3,
            kind: ExportEventKindDto::NoteStart,
            voice_token: Some(41),
            ..base
        });
        forward(ExportEventDto {
            sequence: 4,
            kind: ExportEventKindDto::Reset,
            voice_token: None,
            ..base
        });
        forward(ExportEventDto {
            sequence: 5,
            kind: ExportEventKindDto::NoteStart,
            ..base
        });
        assert_eq!(
            events
                .iter()
                .map(|e| (e.kind, e.voice_token, e.sequence))
                .collect::<Vec<_>>(),
            [
                (ExportEventKindDto::NoteStart, Some(40), 2),
                (ExportEventKindDto::NoteStart, Some(41), 3),
                (ExportEventKindDto::NoteEnd, Some(40), 4),
                (ExportEventKindDto::NoteEnd, Some(41), 5),
                (ExportEventKindDto::NoteStart, Some(40), 6)
            ]
        );
    }
}
