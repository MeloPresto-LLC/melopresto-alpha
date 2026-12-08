// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::error::{api_error, ApiError};
use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::OutputModeName;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedPlatformVoice {
    pub voice_id: u64,
    pub note_on_packets: Vec<Vec<u8>>,
    pub note_off_packets: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlatformDispatchKind {
    NoteStart,
    Release,
    Expression,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformDispatch {
    pub kind: PlatformDispatchKind,
    pub voice_id: Option<u64>,
    pub packets: Vec<Vec<u8>>,
    pub route: String,
    pub mode: OutputModeName,
    pub connection_epoch: u64,
}

#[derive(Debug, Clone)]
struct ActiveVoice {
    note_off_packets: Vec<Vec<u8>>,
    route: String,
    mode: OutputModeName,
    connection_epoch: u64,
}

#[derive(Debug, Clone)]
struct PendingRoute {
    route: String,
    mode: OutputModeName,
}

#[derive(Debug, Clone)]
pub struct RealtimePlatformSession {
    max_voices: usize,
    queue_capacity: usize,
    route: Option<String>,
    mode: Option<OutputModeName>,
    connection_epoch: u64,
    active_voices: BTreeMap<u64, ActiveVoice>,
    note_starts: VecDeque<PlatformDispatch>,
    releases: VecDeque<PlatformDispatch>,
    expression: Option<PlatformDispatch>,
    pending_route: Option<PendingRoute>,
    coalesced_expression_count: u64,
}

impl RealtimePlatformSession {
    pub fn new(max_voices: usize, queue_capacity: usize) -> Result<Self, ApiError> {
        if max_voices == 0 {
            return Err(api_error!(
                RealtimePlatformVoicesOutOfRange,
                "max_voices must be greater than zero";
                value: max_voices, min: 1, max: usize::MAX
            ));
        }
        if queue_capacity < 2 {
            return Err(api_error!(
                RealtimePlatformQueueCapacityOutOfRange,
                "queue_capacity must hold a note start and its reserved release";
                value: queue_capacity, min: 2, max: usize::MAX
            ));
        }
        Ok(Self {
            max_voices,
            queue_capacity,
            route: None,
            mode: None,
            connection_epoch: 0,
            active_voices: BTreeMap::new(),
            note_starts: VecDeque::with_capacity(queue_capacity),
            releases: VecDeque::with_capacity(queue_capacity),
            expression: None,
            pending_route: None,
            coalesced_expression_count: 0,
        })
    }

    pub fn connect(
        &mut self,
        route: impl Into<String>,
        mode: OutputModeName,
    ) -> Result<(), ApiError> {
        if mode == OutputModeName::Unavailable {
            return Err(api_error!(
                RealtimePlatformModeUnavailable,
                "the requested output mode is unavailable"
            ));
        }
        if self.route.is_some() {
            return Err(api_error!(
                RealtimePlatformSessionAlreadyConnected,
                "the session is already connected"
            ));
        }
        self.connection_epoch = self.connection_epoch.wrapping_add(1);
        self.route = Some(route.into());
        self.mode = Some(mode);
        self.pending_route = None;
        self.clear_queued_work();
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.route = None;
        self.mode = None;
        self.pending_route = None;
        self.active_voices.clear();
        self.clear_queued_work();
    }

    pub fn request_route(
        &mut self,
        route: impl Into<String>,
        mode: OutputModeName,
    ) -> Result<bool, ApiError> {
        self.require_connected()?;
        if mode == OutputModeName::Unavailable {
            return Err(api_error!(
                RealtimePlatformModeUnavailable,
                "the requested output mode is unavailable"
            ));
        }
        let pending = PendingRoute {
            route: route.into(),
            mode,
        };
        if self.has_old_route_work() {
            self.pending_route = Some(pending);
            Ok(false)
        } else {
            self.apply_route(pending);
            Ok(true)
        }
    }

    pub fn start_voice(
        &mut self,
        voice: PreparedPlatformVoice,
    ) -> Result<(), ApiError> {
        let (route, mode) = self.current_destination()?;
        if voice.note_on_packets.is_empty() || voice.note_off_packets.is_empty() {
            return Err(api_error!(
                RealtimePlatformVoicePacketsMissing,
                "a prepared voice requires both start and release packets"
            ));
        }
        if self.active_voices.contains_key(&voice.voice_id) {
            return Err(api_error!(
                RealtimePlatformVoiceAlreadyActive,
                "the voice is already active";
                voice_id: voice.voice_id
            ));
        }
        if self.active_voices.len() >= self.max_voices {
            return Err(api_error!(
                RealtimePlatformVoicesFull,
                "the active voice limit is full";
                max: self.max_voices
            ));
        }
        if self.pressure().saturating_add(2) > self.queue_capacity {
            return Err(api_error!(
                RealtimePlatformQueueReleaseUnreservable,
                "the bounded queue cannot reserve the matching release";
                capacity: self.queue_capacity
            ));
        }

        let dispatch = PlatformDispatch {
            kind: PlatformDispatchKind::NoteStart,
            voice_id: Some(voice.voice_id),
            packets: voice.note_on_packets,
            route: route.clone(),
            mode,
            connection_epoch: self.connection_epoch,
        };
        self.active_voices.insert(
            voice.voice_id,
            ActiveVoice {
                note_off_packets: voice.note_off_packets,
                route,
                mode,
                connection_epoch: self.connection_epoch,
            },
        );
        self.note_starts.push_back(dispatch);
        Ok(())
    }

    pub fn end_voice(&mut self, voice_id: u64) -> Result<(), ApiError> {
        let voice = self
            .active_voices
            .remove(&voice_id)
            .ok_or_else(|| {
                api_error!(RealtimePlatformVoiceNotActive, "the voice is not active"; voice_id: voice_id)
            })?;
        if let Some(position) = self
            .note_starts
            .iter()
            .position(|dispatch| dispatch.voice_id == Some(voice_id))
        {
            self.note_starts.remove(position);
            self.finish_pending_route_if_idle();
            return Ok(());
        }
        self.releases.push_back(PlatformDispatch {
            kind: PlatformDispatchKind::Release,
            voice_id: Some(voice_id),
            packets: voice.note_off_packets,
            route: voice.route,
            mode: voice.mode,
            connection_epoch: voice.connection_epoch,
        });
        Ok(())
    }

    pub fn update_expression(&mut self, packets: Vec<Vec<u8>>) -> Result<(), ApiError> {
        let (route, mode) = self.current_destination()?;
        if packets.is_empty() {
            return Err(api_error!(
                RealtimePlatformExpressionPacketsMissing,
                "expression packets must not be empty"
            ));
        }
        let dispatch = PlatformDispatch {
            kind: PlatformDispatchKind::Expression,
            voice_id: None,
            packets,
            route,
            mode,
            connection_epoch: self.connection_epoch,
        };
        if self.expression.replace(dispatch).is_some() {
            self.coalesced_expression_count = self.coalesced_expression_count.saturating_add(1);
            return Ok(());
        }
        if self.pressure() > self.queue_capacity {
            self.expression = None;
            return Err(api_error!(
                RealtimePlatformQueueFull,
                "the bounded queue is full";
                capacity: self.queue_capacity
            ));
        }
        Ok(())
    }

    pub fn reset(&mut self) -> Result<Vec<PlatformDispatch>, ApiError> {
        self.require_connected()?;
        self.note_starts.clear();
        self.releases.clear();
        self.expression = None;
        let releases = self
            .active_voices
            .iter()
            .map(|(voice_id, voice)| PlatformDispatch {
                kind: PlatformDispatchKind::Release,
                voice_id: Some(*voice_id),
                packets: voice.note_off_packets.clone(),
                route: voice.route.clone(),
                mode: voice.mode,
                connection_epoch: voice.connection_epoch,
            })
            .collect();
        self.active_voices.clear();
        self.finish_pending_route_if_idle();
        Ok(releases)
    }

    pub fn take_next(&mut self) -> Option<PlatformDispatch> {
        let dispatch = self
            .releases
            .pop_front()
            .or_else(|| self.note_starts.pop_front())
            .or_else(|| self.expression.take());
        self.finish_pending_route_if_idle();
        dispatch
    }

    pub fn active_voice_count(&self) -> usize {
        self.active_voices.len()
    }

    pub fn has_pending_expression(&self) -> bool {
        self.expression.is_some()
    }

    pub fn coalesced_expression_count(&self) -> u64 {
        self.coalesced_expression_count
    }

    pub fn route(&self) -> Option<&str> {
        self.route.as_deref()
    }

    pub fn mode(&self) -> Option<OutputModeName> {
        self.mode
    }

    fn pressure(&self) -> usize {
        self.active_voices.len()
            + self.note_starts.len()
            + self.releases.len()
            + usize::from(self.expression.is_some())
    }

    fn current_destination(&self) -> Result<(String, OutputModeName), ApiError> {
        Ok((
            self.route
                .clone()
                .ok_or_else(|| api_error!(RealtimePlatformSessionDisconnected, "the session is disconnected"))?,
            self.mode
                .ok_or_else(|| api_error!(RealtimePlatformSessionDisconnected, "the session is disconnected"))?,
        ))
    }

    fn require_connected(&self) -> Result<(), ApiError> {
        self.current_destination().map(|_| ())
    }

    fn has_old_route_work(&self) -> bool {
        !self.active_voices.is_empty()
            || !self.note_starts.is_empty()
            || !self.releases.is_empty()
            || self.expression.is_some()
    }

    fn finish_pending_route_if_idle(&mut self) {
        if !self.has_old_route_work() {
            if let Some(pending) = self.pending_route.take() {
                self.apply_route(pending);
            }
        }
    }

    fn apply_route(&mut self, pending: PendingRoute) {
        self.route = Some(pending.route);
        self.mode = Some(pending.mode);
    }

    fn clear_queued_work(&mut self) {
        self.note_starts.clear();
        self.releases.clear();
        self.expression = None;
    }
}
