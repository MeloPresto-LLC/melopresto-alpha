// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{OscError, OscMessage, OscValue, Result};
use melo_realtime_export::{ExpressionSnapshot, SoundingPitch, VoiceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SuperColliderVoice {
    voice_id: VoiceId,
    node_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuperColliderEncoder<const V: usize> {
    voices: [Option<SuperColliderVoice>; V],
    first_node_id: i32,
    target_group_id: i32,
}

impl<const V: usize> SuperColliderEncoder<V> {
    pub const fn new(first_node_id: i32, target_group_id: i32) -> Result<Self> {
        if V == 0 || first_node_id <= 0 || target_group_id < 0 {
            return Err(OscError::InvalidPacket);
        }
        Ok(Self {
            voices: [None; V],
            first_node_id,
            target_group_id,
        })
    }

    pub fn note_on(
        &mut self,
        voice_id: VoiceId,
        synth_definition: &str,
        pitch: SoundingPitch,
        strength: f32,
    ) -> Result<OscMessage> {
        if synth_definition.is_empty()
            || synth_definition.as_bytes().contains(&0)
            || !strength.is_finite()
            || !(0.0..=1.0).contains(&strength)
            || self
                .voices
                .iter()
                .flatten()
                .any(|voice| voice.voice_id == voice_id)
        {
            return Err(OscError::InvalidPacket);
        }
        let slot = self
            .voices
            .iter()
            .position(Option::is_none)
            .ok_or(OscError::VoiceCapacityExhausted { max: V })?;
        // A voice's node identifier is `first_node_id` plus its slot, and an
        // OSC integer is an `i32`: the encoder has as many node identifiers
        // as lie from `first_node_id` to `i32::MAX`, when that is fewer than
        // its voices.
        let node_ids = (i32::MAX - self.first_node_id) as usize + 1;
        let node_id = self
            .first_node_id
            .checked_add(i32::try_from(slot).map_err(|_| OscError::VoiceCapacityExhausted { max: node_ids.min(V) })?)
            .ok_or(OscError::VoiceCapacityExhausted { max: node_ids.min(V) })?;
        let message = OscMessage::new(
            "/s_new",
            vec![
                OscValue::String(synth_definition.to_owned()),
                OscValue::Int(node_id),
                OscValue::Int(0),
                OscValue::Int(self.target_group_id),
                OscValue::String("frequency_hz".to_owned()),
                OscValue::Float(pitch.frequency_hz() as f32),
                OscValue::String("strength".to_owned()),
                OscValue::Float(strength),
            ],
        )?;
        self.voices[slot] = Some(SuperColliderVoice { voice_id, node_id });
        Ok(message)
    }

    pub fn note_off(&mut self, voice_id: VoiceId) -> Result<OscMessage> {
        let slot = self
            .voices
            .iter()
            .position(|entry| entry.is_some_and(|voice| voice.voice_id == voice_id))
            .ok_or(OscError::UnmatchedNoteOff)?;
        let voice = self.voices[slot]
            .take()
            .expect("matched SuperCollider voice");
        OscMessage::new("/n_free", vec![OscValue::Int(voice.node_id)])
    }
}

pub fn supercollider_expression(
    target_node_id: i32,
    expression: ExpressionSnapshot,
) -> Result<OscMessage> {
    if target_node_id < 0 {
        return Err(OscError::InvalidPacket);
    }
    OscMessage::new(
        "/n_set",
        vec![
            OscValue::Int(target_node_id),
            OscValue::String("arousal".to_owned()),
            OscValue::Float(expression.arousal()),
            OscValue::String("blue_axis".to_owned()),
            OscValue::Float(expression.blue_axis()),
            OscValue::String("motion_vibrato_intensity".to_owned()),
            OscValue::Float(expression.motion_vibrato_intensity()),
            OscValue::String("tremolo_intensity".to_owned()),
            OscValue::Float(expression.tremolo_intensity()),
        ],
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegacyExpressionPacer {
    minimum_interval_micros: u64,
    unchanged_threshold: f32,
    last_emit_micros: Option<u64>,
    last_emitted: Option<ExpressionSnapshot>,
    pending: Option<ExpressionSnapshot>,
    coalesced: u64,
    suppressed: u64,
}

impl LegacyExpressionPacer {
    pub fn new(maximum_rate_hz: f32, unchanged_threshold: f32) -> Result<Self> {
        if !maximum_rate_hz.is_finite()
            || maximum_rate_hz <= 0.0
            || !unchanged_threshold.is_finite()
            || unchanged_threshold < 0.0
        {
            return Err(OscError::InvalidPacket);
        }
        Ok(Self {
            minimum_interval_micros: (1_000_000.0 / maximum_rate_hz).ceil() as u64,
            unchanged_threshold,
            last_emit_micros: None,
            last_emitted: None,
            pending: None,
            coalesced: 0,
            suppressed: 0,
        })
    }

    pub fn project(
        &mut self,
        now_micros: u64,
        target_node_id: i32,
        expression: ExpressionSnapshot,
    ) -> Result<Option<OscMessage>> {
        if self.pending.is_none()
            && self.last_emitted.is_some_and(|last| {
                expression_distance(last, expression) <= self.unchanged_threshold
            })
        {
            self.suppressed += 1;
            return Ok(None);
        }
        if self
            .last_emit_micros
            .is_some_and(|last| now_micros.saturating_sub(last) < self.minimum_interval_micros)
        {
            self.pending = Some(expression);
            self.coalesced += 1;
            return Ok(None);
        }
        self.last_emit_micros = Some(now_micros);
        self.last_emitted = Some(expression);
        self.pending = None;
        supercollider_expression(target_node_id, expression).map(Some)
    }

    pub const fn counters(&self) -> (u64, u64) {
        (self.coalesced, self.suppressed)
    }
}

fn expression_distance(left: ExpressionSnapshot, right: ExpressionSnapshot) -> f32 {
    (left.arousal() - right.arousal())
        .abs()
        .max((left.blue_axis() - right.blue_axis()).abs())
        .max((left.motion_vibrato_intensity() - right.motion_vibrato_intensity()).abs())
        .max((left.tremolo_intensity() - right.tremolo_intensity()).abs())
}
