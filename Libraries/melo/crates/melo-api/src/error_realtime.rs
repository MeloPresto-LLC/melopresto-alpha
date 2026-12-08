// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The codes `melo-api` gives the refusals of the real-time export
//! (`melo-realtime-export`), the MIDI codecs (`melo-midi`) and the OSC (Open
//! Sound Control) codecs (`melo-osc`): one exhaustive `match` per core error,
//! so that the compiler refuses a core error without a code (`KERN-003`).

use crate::error::{api_error, ApiError};
use melo_midi::MidiError;
use melo_osc::OscError;
use crate::error_sound::number;
use melo_realtime_export::{DomainError, DomainReason};

/// A `f64` as a field, or `null` when it is not finite.
fn number64(value: f64) -> serde_json::Value {
    serde_json::Number::from_f64(value).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null)
}

/// The message is the real-time export's own sentence (`DomainError::detail`).
/// A refused tuning keeps `dt-tuning`'s reason and takes its `tuning.*` code.
impl From<DomainError> for ApiError {
    fn from(error: DomainError) -> Self {
        use DomainReason as R;
        let message = error.detail();
        match error.reason() {
            R::Tuning(reason) => ApiError::from(reason),
            R::FrequencyNotPositive { value } => {
                api_error!(RealtimeFrequencyNotPositive, message; value: number64(value))
            }
            R::ExpressionOutOfRange { name, value, min, max } => api_error!(
                RealtimeExpressionOutOfRange, message;
                name: name, value: number(value), min: number(min), max: number(max)
            ),
            R::InformativeNameEmpty => api_error!(RealtimeDefinitionNameEmpty, message),
            R::PrimeBasisUnsupported => api_error!(RealtimeDefinitionPrimeBasisUnsupported, message),
            R::PrimeLimitUnsupported { value } => {
                api_error!(RealtimePrimeLimitOutOfDomain, message; value: value)
            }
            R::CommaMissing => api_error!(RealtimeDefinitionCommaMissing, message),
            R::MappingEmpty => api_error!(RealtimeDefinitionMappingEmpty, message),
            R::MappingMalformed => api_error!(RealtimeDefinitionMappingMalformed, message),
            R::SchemaVersionUnknown { value } => {
                api_error!(RealtimeMessageVersionUnknown, message; value: value)
            }
            R::RevisionZero => api_error!(RealtimeSnapshotRevisionZero, message),
            R::FingerprintMismatch => api_error!(RealtimeFingerprintMismatch, message; protocol: "export"),
            R::NoteStrengthOutOfRange { value, min, max } => api_error!(
                RealtimeNoteStrengthOutOfRange, message;
                value: number(value), min: number(min), max: number(max)
            ),
            R::SchedulerCapacityZero { name } => api_error!(RealtimeSchedulerCapacityZero, message; name: name),
            R::SchedulerReleaseReserveNotSmaller { reserved_release_capacity, life_cycle_capacity } => api_error!(
                RealtimeSchedulerReleaseReserveNotSmaller, message;
                reserved_release_capacity: reserved_release_capacity,
                life_cycle_capacity: life_cycle_capacity
            ),
            R::SchedulerRateNotPositive { name, value } => {
                api_error!(RealtimeSchedulerRateNotPositive, message; name: name, value: number(value))
            }
            R::SchedulerMaximumRateBelowPreferred { preferred_rate, maximum_rate } => api_error!(
                RealtimeSchedulerMaximumRateBelowPreferred, message;
                preferred_rate: number(preferred_rate), maximum_rate: number(maximum_rate)
            ),
            R::SchedulerBurstZero => api_error!(RealtimeSchedulerBurstZero, message),
            R::SchedulerUnchangedThresholdInvalid { value } => {
                api_error!(RealtimeSchedulerUnchangedThresholdInvalid, message; value: number(value))
            }
            R::SchedulerStorageMismatch => api_error!(RealtimeSchedulerPolicyStorageMismatch, message),
            R::NoteStartLaneWrongEvent => api_error!(RealtimeNoteStartLaneWrongEvent, message),
            R::ReleaseLaneWrongEvent => api_error!(RealtimeReleaseLaneWrongEvent, message),
            R::ContinuousLaneWrongEvent => api_error!(RealtimeContinuousLaneWrongEvent, message),
            R::ConfigurationLaneWrongEvent => api_error!(RealtimeConfigurationLaneWrongEvent, message),
            R::ReleaseReserveReached => api_error!(RealtimeLifeCycleQueueReserveReached, message),
            R::LifeCycleQueueFull => api_error!(RealtimeLifeCycleQueueFull, message),
            R::ReleaseCapacityViolated => api_error!(RealtimeReleaseReserveExhausted, message),
            R::ContinuousSlotsFull => api_error!(RealtimeContinuousSlotsFull, message),
            R::ConfigurationQueueFull => api_error!(RealtimeConfigurationQueueFull, message),
            R::RevisionNotNewerThanCurrent => api_error!(RealtimeRevisionNotNewerThanCurrent, message),
            R::RevisionNotNewerThanPending => api_error!(RealtimeRevisionNotNewerThanPending, message),
            R::NoSnapshotStaged => api_error!(RealtimeSnapshotIncomplete, message),
            R::SequenceGap => api_error!(RealtimeSequenceGap, message; protocol: "export"),
            R::NoteStartVoiceMissing => api_error!(RealtimeNoteStartVoiceMissing, message),
            R::VoiceAlreadyActive => api_error!(RealtimeVoiceAlreadyActive, message),
            R::VoiceTableFull { max } => {
                api_error!(RealtimeVoiceCapacityExhausted, message; protocol: "export", max: max)
            }
            R::NoteStartLatticeMissing => api_error!(RealtimeNoteStartLatticeMissing, message),
            R::NoteStartPitchMissing => api_error!(RealtimeNoteStartPitchMissing, message),
            R::NoteEndVoiceMissing => api_error!(RealtimeNoteEndVoiceMissing, message),
            R::NoteEndUnmatched => api_error!(RealtimeNoteOffUnmatched, message; protocol: "export"),
            R::ExpressionMissing => api_error!(RealtimeExpressionEventSnapshotMissing, message),
        }
    }
}

/// The message is `melo-midi`'s `Display` sentence.
impl From<MidiError> for ApiError {
    fn from(error: MidiError) -> Self {
        use MidiError as E;
        let message = error.to_string();
        match error {
            E::AccidentalBankOverflow => api_error!(MidiAccidentalBankOverflow, message),
            E::Disconnected => api_error!(MidiTransportDisconnected, message),
            E::IncompleteMessage => api_error!(MidiMessageIncomplete, message),
            E::IntegrityMismatch => api_error!(MidiIntegrityMismatch, message),
            E::InvalidIdentity => api_error!(MidiIdentityInvalid, message),
            E::InvalidMessage => api_error!(MidiMessageInvalid, message),
            E::InverseUndefined => api_error!(MidiInverseUndefined, message),
            E::NoteOutOfRange => api_error!(MidiNoteOutOfRange, message),
            E::OrganizationIdentityMissing => api_error!(MidiOrganizationIdentityMissing, message),
            E::QueueFull { max } => api_error!(MidiQueueFull, message; max: max),
            E::SequenceGap => api_error!(RealtimeSequenceGap, message; protocol: "midi"),
            E::StaleRevision => api_error!(RealtimeRevisionStale, message; protocol: "midi"),
            E::Timeout => api_error!(MidiExchangeTimedOut, message),
            E::UnmatchedNoteOff => api_error!(RealtimeNoteOffUnmatched, message; protocol: "midi"),
            E::VoiceCapacityExhausted { max } => {
                api_error!(RealtimeVoiceCapacityExhausted, message; protocol: "midi", max: max)
            }
        }
    }
}

/// The message is `melo-osc`'s `Display` sentence.
impl From<OscError> for ApiError {
    fn from(error: OscError) -> Self {
        use OscError as E;
        let message = error.to_string();
        match error {
            E::Backpressure => api_error!(OscQueueBackpressure, message),
            E::ConflictingRevision => api_error!(OscRevisionConflicting, message),
            E::FingerprintMismatch => api_error!(RealtimeFingerprintMismatch, message; protocol: "osc"),
            E::InvalidAddress => api_error!(OscAddressInvalid, message),
            E::InvalidPacket => api_error!(OscPacketInvalid, message),
            E::InvalidString => api_error!(OscStringInvalid, message),
            E::LatticeOutOfScope => api_error!(OscLatticeOutOfScope, message),
            E::MessageTooLarge => api_error!(OscMessageTooLarge, message),
            E::MissingState => api_error!(OscStateMissing, message),
            E::NonstandardTypeTag => api_error!(OscTypeTagNonstandard, message),
            E::StaleRevision => api_error!(RealtimeRevisionStale, message; protocol: "osc"),
            E::UnmatchedNoteOff => api_error!(RealtimeNoteOffUnmatched, message; protocol: "osc"),
            E::VoiceCapacityExhausted { max } => {
                api_error!(RealtimeVoiceCapacityExhausted, message; protocol: "osc", max: max)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ApiErrorCode;
    use std::collections::BTreeSet;

    const EXPORT_REASONS: [DomainReason; 42] = {
        use DomainReason::*;
        [
            FrequencyNotPositive { value: 0.0 },
            ExpressionOutOfRange { name: "arousal", value: 2.0, min: -1.0, max: 1.0 },
            InformativeNameEmpty, PrimeBasisUnsupported, PrimeLimitUnsupported { value: 13 },
            CommaMissing, MappingEmpty, MappingMalformed, SchemaVersionUnknown { value: 2 },
            RevisionZero, FingerprintMismatch, NoteStrengthOutOfRange { value: 2.0, min: 0.0, max: 1.0 },
            SchedulerCapacityZero { name: "life_cycle_capacity" },
            SchedulerReleaseReserveNotSmaller { reserved_release_capacity: 4, life_cycle_capacity: 4 },
            SchedulerRateNotPositive { name: "preferred_rate", value: 0.0 },
            SchedulerMaximumRateBelowPreferred { preferred_rate: 60.0, maximum_rate: 30.0 },
            SchedulerBurstZero, SchedulerUnchangedThresholdInvalid { value: -0.5 },
            SchedulerStorageMismatch, NoteStartLaneWrongEvent,
            ReleaseLaneWrongEvent, ContinuousLaneWrongEvent, ConfigurationLaneWrongEvent,
            ReleaseReserveReached, LifeCycleQueueFull, ReleaseCapacityViolated,
            ContinuousSlotsFull, ConfigurationQueueFull, RevisionNotNewerThanCurrent,
            RevisionNotNewerThanPending, NoSnapshotStaged, SequenceGap, NoteStartVoiceMissing,
            VoiceAlreadyActive, VoiceTableFull { max: 16 }, NoteStartLatticeMissing, NoteStartPitchMissing,
            NoteEndVoiceMissing, NoteEndUnmatched, ExpressionMissing,
            Tuning(dt_tuning::DtTuningError::PeriodNotPositive { value: 0.0 }),
            Tuning(dt_tuning::DtTuningError::GeneratorNegative { value: -1.0 }),
        ]
    };

    const MIDI_ERRORS: [MidiError; 15] = {
        use MidiError::*;
        [
            AccidentalBankOverflow, Disconnected, IncompleteMessage, IntegrityMismatch,
            InvalidIdentity, InvalidMessage, InverseUndefined, NoteOutOfRange,
            OrganizationIdentityMissing, QueueFull { max: 4 }, SequenceGap, StaleRevision, Timeout,
            UnmatchedNoteOff, VoiceCapacityExhausted { max: 64 },
        ]
    };

    const OSC_ERRORS: [OscError; 13] = {
        use OscError::*;
        [
            Backpressure, ConflictingRevision, FingerprintMismatch, InvalidAddress,
            InvalidPacket, InvalidString, LatticeOutOfScope, MessageTooLarge, MissingState,
            NonstandardTypeTag, StaleRevision, UnmatchedNoteOff, VoiceCapacityExhausted { max: 8 },
        ]
    };

    /// The five reasons the three links share (owner's answer 3a of
    /// 2026-11-21): one `realtime` code each, with the link in `protocol`.
    const SHARED: [&str; 5] = [
        "realtime.voice_capacity.exhausted",
        "realtime.note_off.unmatched",
        "realtime.sequence.gap",
        "realtime.revision.stale",
        "realtime.fingerprint.mismatch",
    ];

    /// A refusal of a link's own reason is in the link's area and has no
    /// `protocol`; a refusal of a shared reason has the shared code and
    /// names the link.
    fn assert_area(api: &ApiError, protocol: &str) {
        if SHARED.contains(&api.code_text()) {
            assert_eq!(api.field("protocol"), Some(&serde_json::Value::from(protocol)), "{}", api.code_text());
        } else {
            assert!(api.code_text().starts_with(&format!("{protocol}.")), "{}", api.code_text());
            assert_eq!(api.field("protocol"), None);
        }
    }

    #[test]
    fn the_reasons_the_links_share_have_one_code_each() {
        use std::collections::BTreeMap;
        let mut seen: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        let mut note = |api: ApiError| {
            if SHARED.contains(&api.code_text()) {
                let protocol = api.field("protocol").and_then(|v| v.as_str()).expect("protocol").to_string();
                seen.entry(api.code_text()).or_default().insert(protocol);
            }
        };
        EXPORT_REASONS.iter().for_each(|reason| note(ApiError::from(DomainError::new(*reason))));
        MIDI_ERRORS.iter().for_each(|error| note(ApiError::from(*error)));
        OSC_ERRORS.iter().for_each(|error| note(ApiError::from(*error)));
        let set = |links: &[&str]| links.iter().map(|l| l.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(seen["realtime.voice_capacity.exhausted"], set(&["export", "midi", "osc"]));
        assert_eq!(seen["realtime.note_off.unmatched"], set(&["export", "midi", "osc"]));
        assert_eq!(seen["realtime.sequence.gap"], set(&["export", "midi"]));
        assert_eq!(seen["realtime.revision.stale"], set(&["midi", "osc"]));
        assert_eq!(seen["realtime.fingerprint.mismatch"], set(&["export", "osc"]));
        for code in ApiErrorCode::all() {
            let reason = code.text().strip_prefix("midi.").or_else(|| code.text().strip_prefix("osc."));
            if let Some(reason) = reason {
                assert!(!SHARED.contains(&format!("realtime.{reason}").as_str()), "{}", code.text());
            }
        }
    }

    fn distinct_codes(codes: impl Iterator<Item = ApiErrorCode>) -> BTreeSet<&'static str> {
        codes.map(ApiErrorCode::text).collect()
    }

    #[test]
    fn each_export_reason_has_its_own_code_and_keeps_its_sentence() {
        let codes = distinct_codes(EXPORT_REASONS.iter().map(|reason| {
            let error = ApiError::from(DomainError::new(*reason));
            assert_eq!(error.message(), reason.detail());
            let area = if matches!(reason, DomainReason::Tuning(_)) { "tuning." } else { "realtime." };
            assert!(error.code_text().starts_with(area), "{}", error.code_text());
            error.code()
        }));
        assert_eq!(codes.len(), EXPORT_REASONS.len());
    }

    /// The voice-capacity refusal names the link and carries the limit it
    /// reached (owner's rule of 2026-11-20).
    #[test]
    fn the_voice_capacity_refusal_carries_its_limit() {
        let export = ApiError::from(DomainError::new(DomainReason::VoiceTableFull { max: 16 }));
        let midi = ApiError::from(MidiError::VoiceCapacityExhausted { max: 64 });
        let osc = ApiError::from(OscError::VoiceCapacityExhausted { max: 8 });
        for (api, fields) in [
            (export, r#"{"protocol":"export","max":16}"#),
            (midi, r#"{"protocol":"midi","max":64}"#),
            (osc, r#"{"protocol":"osc","max":8}"#),
        ] {
            assert_eq!(api.code_text(), "realtime.voice_capacity.exhausted");
            assert_eq!(api.fields_json(), fields);
        }
    }

    #[test]
    fn a_refused_scheduler_policy_names_its_cause_and_carries_its_values() {
        let error = ApiError::from(
            melo_realtime_export::SchedulerPolicy::new(4, 2, 2, 4, 60.0, 120.0, 0, 4, 0.0).unwrap_err(),
        );
        assert_eq!(error.code_text(), "realtime.scheduler_release_reserve.not_smaller");
        assert_eq!(error.fields_json(), r#"{"reserved_release_capacity":4,"life_cycle_capacity":4}"#);
        let error = ApiError::from(
            melo_realtime_export::SchedulerPolicy::new(4, 2, 0, 1, 60.0, 120.0, 0, 4, 0.0).unwrap_err(),
        );
        assert_eq!(error.code_text(), "realtime.scheduler_capacity.zero");
        assert_eq!(error.fields_json(), r#"{"name":"configuration_capacity"}"#);
    }

    #[test]
    fn each_midi_error_has_its_own_code_and_a_plain_sentence() {
        let codes = distinct_codes(MIDI_ERRORS.iter().map(|error| {
            let api = ApiError::from(*error);
            assert_area(&api, "midi");
            assert_ne!(api.message(), format!("{error:?}"));
            assert!(api.message().contains(' '), "{}", api.message());
            api.code()
        }));
        assert_eq!(codes.len(), MIDI_ERRORS.len());
    }

    #[test]
    fn each_osc_error_has_its_own_code_and_a_plain_sentence() {
        let codes = distinct_codes(OSC_ERRORS.iter().map(|error| {
            let api = ApiError::from(*error);
            assert_area(&api, "osc");
            assert_ne!(api.message(), format!("{error:?}"));
            assert!(api.message().contains(' '), "{}", api.message());
            api.code()
        }));
        assert_eq!(codes.len(), OSC_ERRORS.len());
    }
}
