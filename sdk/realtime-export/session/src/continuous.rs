// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Bounded, pull-driven scheduling for continuous numeric controls.
//!
//! Configure every `(control_id, scope)` slot before playback. Offering a
//! snapshot performs no allocation; `drain` returns at most one update per
//! configured slot and does not create a thread or timer.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlScope {
    Global,
    Voice(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlDescriptor {
    pub control_id: u32,
    pub scope: ControlScope,
    pub min: f64,
    pub max: f64,
    pub quantum: f64,
    pub min_interval_ns: u64,
    pub wire_cost: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputBudget {
    /// Bytes replenished each second. The scheduler uses integer token
    /// accounting and retains fractional-byte refill between calls.
    pub bytes_per_second: u64,
    /// Maximum accumulated byte tokens, including the initial burst.
    pub burst_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateEntry {
    pub control_id: u32,
    pub scope: ControlScope,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StateSnapshot {
    pub revision: u64,
    /// May be sparse: entries absent from a snapshot retain their latest
    /// desired value.
    pub entries: Vec<StateEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContinuousUpdate {
    pub revision: u64,
    pub control_id: u32,
    pub scope: ControlScope,
    pub value: f64,
    pub wire_cost: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedulerError {
    InvalidConfiguration(&'static str),
    StaleRevision {
        last: u64,
        incoming: u64,
    },
    TooManyEntries {
        maximum: usize,
        incoming: usize,
    },
    UnknownControl {
        control_id: u32,
        scope: ControlScope,
    },
    InactiveVoice {
        voice: u64,
    },
    DuplicateEntry {
        control_id: u32,
        scope: ControlScope,
    },
    NonFiniteValue {
        control_id: u32,
        scope: ControlScope,
    },
    OutOfRange {
        control_id: u32,
        scope: ControlScope,
    },
    NoVoiceSlots {
        voice: u64,
    },
    VoiceTokenInUse {
        voice: u64,
    },
}

#[derive(Debug, Clone)]
struct Slot {
    descriptor: ControlDescriptor,
    active: bool,
    desired: Option<f64>,
    desired_revision: u64,
    emitted: Option<f64>,
    last_emit_ns: Option<u64>,
}

/// A bounded scheduler for slowly changing numeric state. Each configured
/// slot owns its latest desired value and last emitted wire value. Calling
/// `drain` hands updates to the caller and counts them as emitted.
#[derive(Debug, Clone)]
pub struct ContinuousScheduler {
    slots: Vec<Slot>,
    last_revision: Option<u64>,
    budget: OutputBudget,
    tokens: u64,
    refill_remainder: u128,
    last_refill_ns: u64,
    round_robin: usize,
}

impl ContinuousScheduler {
    /// Creates a scheduler with fixed slot storage. `now_ns` establishes the
    /// token-bucket clock and the initial full burst.
    pub fn new(
        descriptors: Vec<ControlDescriptor>,
        budget: OutputBudget,
        now_ns: u64,
    ) -> Result<Self, SchedulerError> {
        if budget.bytes_per_second == 0 || budget.burst_bytes == 0 {
            return Err(SchedulerError::InvalidConfiguration(
                "output rate and burst must both be positive",
            ));
        }

        for (index, descriptor) in descriptors.iter().enumerate() {
            if !descriptor.min.is_finite()
                || !descriptor.max.is_finite()
                || !descriptor.quantum.is_finite()
                || descriptor.min >= descriptor.max
                || descriptor.quantum <= 0.0
                || descriptor.wire_cost == 0
                || u64::from(descriptor.wire_cost) > budget.burst_bytes
            {
                return Err(SchedulerError::InvalidConfiguration(
                    "control ranges, quantum, wire cost, and burst are invalid",
                ));
            }
            let steps = (descriptor.max - descriptor.min) / descriptor.quantum;
            let nearest = steps.round();
            if !steps.is_finite() || (steps - nearest).abs() > 1e-9 * steps.abs().max(1.0) {
                return Err(SchedulerError::InvalidConfiguration(
                    "maximum must lie on the control quantum grid",
                ));
            }
            if descriptors[..index].iter().any(|prior| {
                prior.control_id == descriptor.control_id && prior.scope == descriptor.scope
            }) {
                return Err(SchedulerError::InvalidConfiguration(
                    "control and scope pairs must be unique",
                ));
            }
        }

        let slots = descriptors
            .into_iter()
            .map(|descriptor| Slot {
                descriptor,
                active: true,
                desired: None,
                desired_revision: 0,
                emitted: None,
                last_emit_ns: None,
            })
            .collect();
        Ok(Self {
            slots,
            last_revision: None,
            budget,
            tokens: budget.burst_bytes,
            refill_remainder: 0,
            last_refill_ns: now_ns,
            round_robin: 0,
        })
    }

    /// Accepts a strictly newer sparse snapshot atomically. Invalid entries
    /// reject the whole snapshot without advancing the accepted revision.
    /// This path scans preallocated slots and does not grow any collection.
    pub fn offer(&mut self, snapshot: &StateSnapshot) -> Result<(), SchedulerError> {
        if let Some(last) = self.last_revision {
            if snapshot.revision <= last {
                return Err(SchedulerError::StaleRevision {
                    last,
                    incoming: snapshot.revision,
                });
            }
        }
        if snapshot.entries.len() > self.slots.len() {
            return Err(SchedulerError::TooManyEntries {
                maximum: self.slots.len(),
                incoming: snapshot.entries.len(),
            });
        }

        for (index, entry) in snapshot.entries.iter().enumerate() {
            let slot_index = self
                .find_slot(entry.control_id, entry.scope)
                .ok_or_else(|| {
                    if let ControlScope::Voice(voice) = entry.scope {
                        if self.slots.iter().any(|slot| {
                            slot.descriptor.control_id == entry.control_id
                                && slot.descriptor.scope == ControlScope::Voice(voice)
                                && !slot.active
                        }) {
                            SchedulerError::InactiveVoice { voice }
                        } else {
                            SchedulerError::UnknownControl {
                                control_id: entry.control_id,
                                scope: entry.scope,
                            }
                        }
                    } else {
                        SchedulerError::UnknownControl {
                            control_id: entry.control_id,
                            scope: entry.scope,
                        }
                    }
                })?;
            if snapshot.entries[..index]
                .iter()
                .any(|prior| prior.control_id == entry.control_id && prior.scope == entry.scope)
            {
                return Err(SchedulerError::DuplicateEntry {
                    control_id: entry.control_id,
                    scope: entry.scope,
                });
            }
            if !entry.value.is_finite() {
                return Err(SchedulerError::NonFiniteValue {
                    control_id: entry.control_id,
                    scope: entry.scope,
                });
            }
            let descriptor = self.slots[slot_index].descriptor;
            if entry.value < descriptor.min || entry.value > descriptor.max {
                return Err(SchedulerError::OutOfRange {
                    control_id: entry.control_id,
                    scope: entry.scope,
                });
            }
        }

        for entry in &snapshot.entries {
            let index = self
                .find_slot(entry.control_id, entry.scope)
                .expect("validated entries have configured slots");
            let descriptor = self.slots[index].descriptor;
            let steps = ((entry.value - descriptor.min) / descriptor.quantum).round();
            let value = (descriptor.min + steps * descriptor.quantum)
                .max(descriptor.min)
                .min(descriptor.max);
            let slot = &mut self.slots[index];
            slot.desired = Some(if value == 0.0 { 0.0 } else { value });
            slot.desired_revision = snapshot.revision;
        }
        self.last_revision = Some(snapshot.revision);
        Ok(())
    }

    /// Returns updates currently allowed by per-control pacing and the shared
    /// byte-rate budget. Each configured slot is inspected at most once.
    pub fn drain(&mut self, now_ns: u64) -> Vec<ContinuousUpdate> {
        if !self.has_pending() {
            return Vec::new();
        }
        self.refill(now_ns);
        let len = self.slots.len();
        let mut updates = Vec::with_capacity(len);
        if len == 0 {
            return updates;
        }

        let start = self.round_robin % len;
        for offset in 0..len {
            let index = (start + offset) % len;
            let slot = &self.slots[index];
            let Some(value) = slot.desired else { continue };
            if !slot.active || slot.emitted == Some(value) {
                continue;
            }
            if let Some(last_emit_ns) = slot.last_emit_ns {
                if now_ns.saturating_sub(last_emit_ns) < slot.descriptor.min_interval_ns {
                    continue;
                }
            }
            let cost = u64::from(slot.descriptor.wire_cost);
            if self.tokens < cost {
                continue;
            }
            self.tokens -= cost;
            updates.push(ContinuousUpdate {
                revision: slot.desired_revision,
                control_id: slot.descriptor.control_id,
                scope: slot.descriptor.scope,
                value,
                wire_cost: slot.descriptor.wire_cost,
            });
            let slot = &mut self.slots[index];
            slot.emitted = Some(value);
            slot.last_emit_ns = Some(now_ns);
            self.round_robin = (index + 1) % len;
        }
        updates
    }

    /// True when at least one active slot has a desired wire value different
    /// from its last emitted value.
    pub fn has_pending(&self) -> bool {
        self.slots
            .iter()
            .any(|slot| slot.active && slot.desired.is_some() && slot.desired != slot.emitted)
    }

    /// Records a value that the caller has already written to the receiver,
    /// without consuming budget or advancing the snapshot revision fence.
    pub fn seed_emitted(
        &mut self,
        control_id: u32,
        scope: ControlScope,
        value: f64,
    ) -> Result<(), SchedulerError> {
        let index = self.find_slot(control_id, scope).ok_or_else(|| {
            if let ControlScope::Voice(voice) = scope {
                if self.slots.iter().any(|slot| {
                    slot.descriptor.control_id == control_id
                        && slot.descriptor.scope == ControlScope::Voice(voice)
                        && !slot.active
                }) {
                    SchedulerError::InactiveVoice { voice }
                } else {
                    SchedulerError::UnknownControl { control_id, scope }
                }
            } else {
                SchedulerError::UnknownControl { control_id, scope }
            }
        })?;
        let descriptor = self.slots[index].descriptor;
        if !value.is_finite() {
            return Err(SchedulerError::NonFiniteValue { control_id, scope });
        }
        if value < descriptor.min || value > descriptor.max {
            return Err(SchedulerError::OutOfRange { control_id, scope });
        }
        let steps = ((value - descriptor.min) / descriptor.quantum).round();
        let quantized = (descriptor.min + steps * descriptor.quantum)
            .max(descriptor.min)
            .min(descriptor.max);
        let slot = &mut self.slots[index];
        slot.desired = Some(if quantized == 0.0 { 0.0 } else { quantized });
        slot.emitted = slot.desired;
        slot.last_emit_ns = None;
        Ok(())
    }

    /// Clears every desired/emitted control value while preserving configured
    /// slots and the scheduler's monotonic revision fence. Use this after a
    /// lifecycle reset so stale global controls cannot be emitted afterward.
    pub fn clear_pending(&mut self) {
        for slot in &mut self.slots {
            slot.desired = None;
            slot.emitted = None;
            slot.last_emit_ns = None;
        }
    }

    /// Earliest useful time to call `drain` for pending state. Returns `None`
    /// when every desired value is already emitted or has been purged.
    pub fn next_deadline_ns(&mut self, now_ns: u64) -> Option<u64> {
        self.refill(now_ns);
        self.slots
            .iter()
            .filter_map(|slot| {
                let value = slot.desired?;
                if !slot.active || slot.emitted == Some(value) {
                    return None;
                }
                let interval_deadline = slot.last_emit_ns.map_or(now_ns, |last| {
                    last.saturating_add(slot.descriptor.min_interval_ns)
                });
                let cost = u64::from(slot.descriptor.wire_cost);
                let budget_deadline = if self.tokens >= cost {
                    now_ns
                } else {
                    let missing = u128::from(cost - self.tokens);
                    let numerator =
                        (missing * 1_000_000_000u128).saturating_sub(self.refill_remainder);
                    let rate = u128::from(self.budget.bytes_per_second);
                    let wait_ns = ((numerator + rate - 1) / rate).min(u128::from(u64::MAX)) as u64;
                    now_ns.saturating_add(wait_ns)
                };
                Some(interval_deadline.max(budget_deadline))
            })
            .min()
    }

    /// Cancels and disables every slot for a released voice token. A later
    /// offer using that token is rejected until the reserved slots are rebound.
    pub fn purge_voice(&mut self, voice: u64) -> usize {
        let mut purged = 0;
        for slot in &mut self.slots {
            if slot.descriptor.scope == ControlScope::Voice(voice) {
                slot.active = false;
                slot.desired = None;
                slot.emitted = None;
                slot.last_emit_ns = None;
                purged += 1;
            }
        }
        purged
    }

    /// Reassigns all reserved slots of a released voice to a fresh token,
    /// clearing their state before they can accept updates for the new voice.
    pub fn rebind_voice(
        &mut self,
        old_voice: u64,
        new_voice: u64,
    ) -> Result<usize, SchedulerError> {
        if self
            .slots
            .iter()
            .any(|slot| slot.descriptor.scope == ControlScope::Voice(new_voice))
        {
            return Err(SchedulerError::VoiceTokenInUse { voice: new_voice });
        }
        let mut rebound = 0;
        for slot in &mut self.slots {
            if slot.descriptor.scope == ControlScope::Voice(old_voice) {
                slot.descriptor.scope = ControlScope::Voice(new_voice);
                slot.active = true;
                slot.desired = None;
                slot.emitted = None;
                slot.last_emit_ns = None;
                rebound += 1;
            }
        }
        if rebound == 0 {
            return Err(SchedulerError::NoVoiceSlots { voice: old_voice });
        }
        Ok(rebound)
    }

    fn find_slot(&self, control_id: u32, scope: ControlScope) -> Option<usize> {
        self.slots.iter().position(|slot| {
            slot.active
                && slot.descriptor.control_id == control_id
                && slot.descriptor.scope == scope
        })
    }

    fn refill(&mut self, now_ns: u64) {
        if now_ns <= self.last_refill_ns {
            return;
        }
        let elapsed = u128::from(now_ns - self.last_refill_ns);
        let numerator = elapsed * u128::from(self.budget.bytes_per_second) + self.refill_remainder;
        let added = numerator / 1_000_000_000u128;
        self.refill_remainder = numerator % 1_000_000_000u128;
        let room = self.budget.burst_bytes.saturating_sub(self.tokens);
        if added >= u128::from(room) {
            self.tokens = self.budget.burst_bytes;
            self.refill_remainder = 0;
        } else {
            self.tokens += added as u64;
        }
        self.last_refill_ns = now_ns;
    }
}
