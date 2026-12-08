// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! Protocol-neutral real-time export domain for MeloPresto.
//!
//! This crate owns musical export facts and bounded scheduling policy. It owns
//! no device or socket input/output and performs no protocol encoding.

#![forbid(unsafe_code)]

pub use dt_tuning::DtTuning;
use dt_tuning::DtTuningError;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::num::NonZeroU64;

pub const NATIVE_SCHEMA_VERSION: u16 = 1;
/// The event sequence number from which a newly created tuning snapshot
/// applies: the first event of a performance.
pub const FIRST_EFFECTIVE_SEQUENCE: u64 = 1;
/// The strengths a note may start with: silent to full.
pub const NOTE_STRENGTHS: core::ops::RangeInclusive<f32> = 0.0..=1.0;
pub const PRIME_BASIS_11_LIMIT: [u8; 5] = [2, 3, 5, 7, 11];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDiagnosticCode {
    AccidentalBankOverflow,
    CapabilityUnknown,
    ConfigurationFailed,
    ConflictingGlobalPitchBend,
    FingerprintMismatch,
    IncompleteSnapshot,
    IntegrityMismatch,
    InverseUndefined,
    LatticeOutOfScope,
    ModeUnavailable,
    NonstandardTypeTag,
    NoteOutOfRange,
    OrganizationIdentityMissing,
    PrimeLimitOutOfDomain,
    QueueOverflow,
    SnapshotFieldOutOfRange,
    SnapshotSequenceGap,
    StaleRevision,
    TransportDisconnected,
    UnknownMessageVersion,
    UnmatchedNoteOff,
    UnsupportedControl,
    VoiceCapacityExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Information,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportDiagnostic {
    pub sequence: u64,
    pub code: ExportDiagnosticCode,
    pub severity: DiagnosticSeverity,
    pub detail: String,
    pub voice_id: Option<VoiceId>,
    pub report_id: Option<String>,
}

/// Why the real-time export refused: one reason per sentence, with the values
/// that differ from case to case as data. [`DomainReason::code`] is the
/// wire-protocol diagnostic code the reason travels under, and `Display`
/// writes the sentence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DomainReason {
    /// A tuning that `dt-tuning` refused.
    Tuning(DtTuningError),
    /// A sounding frequency that is not a finite positive number of hertz.
    FrequencyNotPositive { value: f64 },
    /// An expression value (`name` is `arousal`, `blue_axis`,
    /// `motion_vibrato_intensity` or `tremolo_intensity`) that is not finite
    /// or lies outside `min..=max`.
    ExpressionOutOfRange { name: &'static str, value: f32, min: f32, max: f32 },
    /// A temperament definition whose informative name is empty.
    InformativeNameEmpty,
    /// A temperament definition whose prime basis is not 2, 3, 5, 7, 11 in order.
    PrimeBasisUnsupported,
    /// A temperament definition whose prime limit is not 5, 7 or 11.
    PrimeLimitUnsupported { value: u8 },
    /// A temperament definition with no comma.
    CommaMissing,
    /// A temperament definition whose canonical mapping is empty.
    MappingEmpty,
    /// A temperament definition whose canonical mapping is not two rows of five whole numbers.
    MappingMalformed,
    /// A snapshot whose schema version is not the one this crate reads.
    SchemaVersionUnknown { value: u16 },
    /// A snapshot whose revision is zero.
    RevisionZero,
    /// A received snapshot whose fingerprint is not the definition's.
    FingerprintMismatch,
    /// A note strength that is not finite or lies outside `min..=max`
    /// ([`NOTE_STRENGTHS`]).
    NoteStrengthOutOfRange { value: f32, min: f32, max: f32 },
    /// A scheduler policy capacity (`name` is `life_cycle_capacity`,
    /// `continuous_slots`, `configuration_capacity` or
    /// `reserved_release_capacity`) that is zero.
    SchedulerCapacityZero { name: &'static str },
    /// A scheduler policy whose release reserve is not smaller than its
    /// life-cycle capacity.
    SchedulerReleaseReserveNotSmaller { reserved_release_capacity: usize, life_cycle_capacity: usize },
    /// A scheduler policy rate (`name` is `preferred_rate` or `maximum_rate`)
    /// that is not a finite positive number.
    SchedulerRateNotPositive { name: &'static str, value: f32 },
    /// A scheduler policy whose maximum rate is below its preferred rate.
    SchedulerMaximumRateBelowPreferred { preferred_rate: f32, maximum_rate: f32 },
    /// A scheduler policy whose maximum burst is zero.
    SchedulerBurstZero,
    /// A scheduler policy whose unchanged-value threshold is not finite or is
    /// negative.
    SchedulerUnchangedThresholdInvalid { value: f32 },
    /// A scheduler policy whose capacities are not the scheduler's storage.
    SchedulerStorageMismatch,
    /// A note-start lane operation given another kind of event.
    NoteStartLaneWrongEvent,
    /// A release lane operation given an event that is not a release.
    ReleaseLaneWrongEvent,
    /// A continuous lane operation given an event that is not an expression.
    ContinuousLaneWrongEvent,
    /// A configuration lane operation given an event that is not a snapshot.
    ConfigurationLaneWrongEvent,
    /// A note start that would use the capacity reserved for releases.
    ReleaseReserveReached,
    /// A full life-cycle queue.
    LifeCycleQueueFull,
    /// A release that found the release reserve used up.
    ReleaseCapacityViolated,
    /// Full continuous latest-value slots.
    ContinuousSlotsFull,
    /// A full configuration queue.
    ConfigurationQueueFull,
    /// A staged snapshot whose revision is not newer than the active one.
    RevisionNotNewerThanCurrent,
    /// A staged snapshot whose revision is not newer than the pending one.
    RevisionNotNewerThanPending,
    /// A commit with no snapshot staged.
    NoSnapshotStaged,
    /// An event whose sequence number is not the next one.
    SequenceGap,
    /// A note start with no voice identity.
    NoteStartVoiceMissing,
    /// A note start whose voice identity is already active.
    VoiceAlreadyActive,
    /// A note start with no free voice: `max` is the number of voices the
    /// export state holds (its capacity `V`).
    VoiceTableFull { max: usize },
    /// A note start with no lattice identity.
    NoteStartLatticeMissing,
    /// A note start with no sounding pitch.
    NoteStartPitchMissing,
    /// A note end with no voice identity.
    NoteEndVoiceMissing,
    /// A note end that matches no active voice.
    NoteEndUnmatched,
    /// An expression event with no expression snapshot.
    ExpressionMissing,
}

impl DomainReason {
    /// The wire-protocol diagnostic code the reason travels under.
    /// The refusal of the note strength `value`, with the limits of [`NOTE_STRENGTHS`].
    pub const fn note_strength_out_of_range(value: f32) -> Self {
        Self::NoteStrengthOutOfRange { value, min: *NOTE_STRENGTHS.start(), max: *NOTE_STRENGTHS.end() }
    }

    pub const fn code(self) -> ExportDiagnosticCode {
        use ExportDiagnosticCode as C;
        match self {
            Self::Tuning(_)
            | Self::FrequencyNotPositive { .. }
            | Self::ExpressionOutOfRange { .. }
            | Self::InformativeNameEmpty
            | Self::PrimeBasisUnsupported
            | Self::CommaMissing
            | Self::MappingEmpty
            | Self::MappingMalformed
            | Self::RevisionZero
            | Self::NoteStrengthOutOfRange { .. }
            | Self::SchedulerCapacityZero { .. }
            | Self::SchedulerReleaseReserveNotSmaller { .. }
            | Self::SchedulerRateNotPositive { .. }
            | Self::SchedulerMaximumRateBelowPreferred { .. }
            | Self::SchedulerBurstZero
            | Self::SchedulerUnchangedThresholdInvalid { .. } => C::SnapshotFieldOutOfRange,
            Self::PrimeLimitUnsupported { .. } => C::PrimeLimitOutOfDomain,
            Self::SchemaVersionUnknown { .. } => C::UnknownMessageVersion,
            Self::FingerprintMismatch => C::FingerprintMismatch,
            Self::SchedulerStorageMismatch
            | Self::NoteStartLaneWrongEvent
            | Self::ReleaseLaneWrongEvent
            | Self::ContinuousLaneWrongEvent
            | Self::ConfigurationLaneWrongEvent
            | Self::NoteStartVoiceMissing
            | Self::VoiceAlreadyActive
            | Self::NoteStartLatticeMissing
            | Self::NoteStartPitchMissing
            | Self::ExpressionMissing => C::ConfigurationFailed,
            Self::ReleaseReserveReached
            | Self::LifeCycleQueueFull
            | Self::ReleaseCapacityViolated
            | Self::ContinuousSlotsFull
            | Self::ConfigurationQueueFull => C::QueueOverflow,
            Self::RevisionNotNewerThanCurrent | Self::RevisionNotNewerThanPending => C::StaleRevision,
            Self::NoSnapshotStaged => C::IncompleteSnapshot,
            Self::SequenceGap => C::SnapshotSequenceGap,
            Self::VoiceTableFull { .. } => C::VoiceCapacityExhausted,
            Self::NoteEndVoiceMissing | Self::NoteEndUnmatched => C::UnmatchedNoteOff,
        }
    }

    /// The sentence.
    pub const fn detail(self) -> &'static str {
        match self {
            Self::Tuning(error) => error.detail(),
            Self::FrequencyNotPositive { .. } => "frequency must be finite and positive",
            Self::ExpressionOutOfRange { .. } => {
                "expression value is non-finite or outside its semantic range"
            }
            Self::InformativeNameEmpty => "informative name must not be empty",
            Self::PrimeBasisUnsupported => "version 1 requires the ordered prime basis 2,3,5,7,11",
            Self::PrimeLimitUnsupported { .. } => "prime limit must be 5, 7, or 11",
            Self::CommaMissing => "temperament definition requires at least one comma monzo",
            Self::MappingEmpty => "canonical mapping must not be empty",
            Self::MappingMalformed => {
                "canonical mapping must be an exact two-row, five-column integer matrix"
            }
            Self::SchemaVersionUnknown { .. } => "unsupported snapshot schema version",
            Self::RevisionZero => "snapshot revision must be nonzero",
            Self::FingerprintMismatch => {
                "transmitted temperament fingerprint does not match the exact definition"
            }
            Self::NoteStrengthOutOfRange { .. } => "note strength must be finite and normalized",
            Self::SchedulerCapacityZero { .. } => "scheduler policy capacity must be nonzero",
            Self::SchedulerReleaseReserveNotSmaller { .. } => {
                "scheduler policy release reserve must be smaller than the life-cycle capacity"
            }
            Self::SchedulerRateNotPositive { .. } => {
                "scheduler policy rate must be finite and positive"
            }
            Self::SchedulerMaximumRateBelowPreferred { .. } => {
                "scheduler policy maximum rate must not be below the preferred rate"
            }
            Self::SchedulerBurstZero => "scheduler policy maximum burst must be nonzero",
            Self::SchedulerUnchangedThresholdInvalid { .. } => {
                "scheduler policy unchanged-value threshold must be finite and nonnegative"
            }
            Self::SchedulerStorageMismatch => {
                "scheduler policy capacities do not match its fixed storage"
            }
            Self::NoteStartLaneWrongEvent => {
                "note-start lane operation received a different event kind"
            }
            Self::ReleaseLaneWrongEvent => "release-reserved operation received a non-release event",
            Self::ContinuousLaneWrongEvent => {
                "continuous lane operation received a non-expression event"
            }
            Self::ConfigurationLaneWrongEvent => {
                "configuration lane operation received a non-snapshot event"
            }
            Self::ReleaseReserveReached => "note start would consume release-reserved capacity",
            Self::LifeCycleQueueFull => "life-cycle queue is full",
            Self::ReleaseCapacityViolated => "release capacity invariant was violated",
            Self::ContinuousSlotsFull => "continuous latest-value slots are full",
            Self::ConfigurationQueueFull => "configuration queue is full",
            Self::RevisionNotNewerThanCurrent => "snapshot revision is not newer than current state",
            Self::RevisionNotNewerThanPending => "snapshot revision is not newer than pending state",
            Self::NoSnapshotStaged => "no complete validated snapshot is staged",
            Self::SequenceGap => "event sequence is duplicated, stale, or contains a gap",
            Self::NoteStartVoiceMissing => "note start lacks voice identity",
            Self::VoiceAlreadyActive => "voice identity is already active",
            Self::VoiceTableFull { .. } => "active voice table is full",
            Self::NoteStartLatticeMissing => "note start lacks lattice identity",
            Self::NoteStartPitchMissing => "note start lacks final pitch",
            Self::NoteEndVoiceMissing => "note end lacks voice identity",
            Self::NoteEndUnmatched => "no active voice matches this note end",
            Self::ExpressionMissing => "expression event lacks a snapshot",
        }
    }
}

/// A refusal of the real-time export: its reason, which gives the
/// wire-protocol diagnostic code and the sentence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DomainError {
    reason: DomainReason,
}

impl DomainError {
    pub const fn new(reason: DomainReason) -> Self {
        Self { reason }
    }

    pub const fn reason(self) -> DomainReason {
        self.reason
    }

    pub const fn code(self) -> ExportDiagnosticCode {
        self.reason.code()
    }

    pub const fn detail(self) -> &'static str {
        self.reason.detail()
    }
}

impl std::fmt::Display for DomainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.detail())
    }
}

impl std::error::Error for DomainError {}

pub type Result<T> = std::result::Result<T, DomainError>;

/// A refused tuning keeps `dt-tuning`'s reason; it travels as a snapshot
/// field out of range, with the same detail.
impl From<DtTuningError> for DomainError {
    fn from(error: DtTuningError) -> Self {
        DomainError::new(DomainReason::Tuning(error))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LatticePoint {
    n_per: i32,
    n_gen: i32,
}

impl LatticePoint {
    pub const fn new(n_per: i32, n_gen: i32) -> Self {
        Self { n_per, n_gen }
    }

    pub const fn n_per(self) -> i32 {
        self.n_per
    }

    pub const fn n_gen(self) -> i32 {
        self.n_gen
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoiceId(NonZeroU64);

impl VoiceId {
    pub fn new(token: u64) -> Option<Self> {
        NonZeroU64::new(token).map(Self)
    }

    pub const fn token(self) -> NonZeroU64 {
        self.0
    }
}

/// The frequency a note sounds at. How a wire protocol states that frequency
/// (a note number and an offset, a tuning message) is that protocol's codec's
/// arithmetic (`KERN-013`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundingPitch {
    frequency_hz: f64,
}

impl SoundingPitch {
    pub fn from_frequency_hz(frequency_hz: f64) -> Result<Self> {
        if !frequency_hz.is_finite() || frequency_hz <= 0.0 {
            return Err(DomainError::new(DomainReason::FrequencyNotPositive { value: frequency_hz }));
        }
        Ok(Self { frequency_hz })
    }

    pub const fn frequency_hz(self) -> f64 {
        self.frequency_hz
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpressionSnapshot {
    arousal: f32,
    blue_axis: f32,
    motion_vibrato_intensity: f32,
    tremolo_intensity: f32,
}

impl ExpressionSnapshot {
    pub fn new(
        arousal: f32,
        blue_axis: f32,
        motion_vibrato_intensity: f32,
        tremolo_intensity: f32,
    ) -> Result<Self> {
        // Arousal, vibrato intensity and tremolo intensity are checked against
        // their definitions in `melo-defaults` (`KERN-010`).
        use melo_defaults::expression_controls::{
            AROUSAL_CONTROL, TREMOLO_INTENSITY_CONTROL, VIBRATO_INTENSITY_CONTROL,
        };
        for (name, value, min, max) in [
            ("arousal", arousal, AROUSAL_CONTROL.min, AROUSAL_CONTROL.max),
            ("blue_axis", blue_axis, -1.0, 1.0),
            (
                "motion_vibrato_intensity",
                motion_vibrato_intensity,
                VIBRATO_INTENSITY_CONTROL.min,
                VIBRATO_INTENSITY_CONTROL.max,
            ),
            (
                "tremolo_intensity",
                tremolo_intensity,
                TREMOLO_INTENSITY_CONTROL.min,
                TREMOLO_INTENSITY_CONTROL.max,
            ),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(DomainError::new(DomainReason::ExpressionOutOfRange {
                    name,
                    value,
                    min,
                    max,
                }));
            }
        }
        Ok(Self {
            arousal,
            blue_axis,
            motion_vibrato_intensity,
            tremolo_intensity,
        })
    }

    pub const fn arousal(self) -> f32 {
        self.arousal
    }

    pub const fn blue_axis(self) -> f32 {
        self.blue_axis
    }

    pub const fn motion_vibrato_intensity(self) -> f32 {
        self.motion_vibrato_intensity
    }

    pub const fn tremolo_intensity(self) -> f32 {
        self.tremolo_intensity
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemperamentFingerprint {
    algorithm_version: u16,
    canonical_identity: String,
    sha256: [u8; 32],
}

impl TemperamentFingerprint {
    fn compute(canonical_identity: String) -> Self {
        let digest = Sha256::digest(canonical_identity.as_bytes());
        let mut sha256 = [0_u8; 32];
        sha256.copy_from_slice(&digest);
        Self {
            algorithm_version: 1,
            canonical_identity,
            sha256,
        }
    }

    pub const fn algorithm_version(&self) -> u16 {
        self.algorithm_version
    }

    pub fn canonical_identity(&self) -> &str {
        &self.canonical_identity
    }

    pub const fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtDefinition {
    informative_name: String,
    prime_basis: [u8; 5],
    period_monzo: [i32; 5],
    generator_monzo: [i32; 5],
    comma_monzos: Vec<[i32; 5]>,
    subgroup_basis_monzos: Vec<[i32; 5]>,
    canonical_mapping: String,
    prime_limit: u8,
    fingerprint: TemperamentFingerprint,
}

impl DtDefinition {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        informative_name: impl Into<String>,
        prime_basis: [u8; 5],
        period_monzo: [i32; 5],
        generator_monzo: [i32; 5],
        comma_monzos: Vec<[i32; 5]>,
        subgroup_basis_monzos: Vec<[i32; 5]>,
        canonical_mapping: impl Into<String>,
        prime_limit: u8,
    ) -> Result<Self> {
        let informative_name = informative_name.into();
        let canonical_mapping = canonical_mapping.into();
        if informative_name.trim().is_empty() {
            return Err(DomainError::new(DomainReason::InformativeNameEmpty));
        }
        if prime_basis != PRIME_BASIS_11_LIMIT {
            return Err(DomainError::new(DomainReason::PrimeBasisUnsupported));
        }
        if !matches!(prime_limit, 5 | 7 | 11) {
            return Err(DomainError::new(DomainReason::PrimeLimitUnsupported { value: prime_limit }));
        }
        if comma_monzos.is_empty() {
            return Err(DomainError::new(DomainReason::CommaMissing));
        }
        if canonical_mapping.trim().is_empty() {
            return Err(DomainError::new(DomainReason::MappingEmpty));
        }
        if !canonical_mapping_is_valid(&canonical_mapping) {
            return Err(DomainError::new(DomainReason::MappingMalformed));
        }
        let canonical_identity = canonical_definition_identity(
            prime_basis,
            period_monzo,
            generator_monzo,
            &comma_monzos,
            &subgroup_basis_monzos,
            &canonical_mapping,
            prime_limit,
        );
        let fingerprint = TemperamentFingerprint::compute(canonical_identity);
        Ok(Self {
            informative_name,
            prime_basis,
            period_monzo,
            generator_monzo,
            comma_monzos,
            subgroup_basis_monzos,
            canonical_mapping,
            prime_limit,
            fingerprint,
        })
    }

    pub fn informative_name(&self) -> &str {
        &self.informative_name
    }

    pub const fn prime_basis(&self) -> [u8; 5] {
        self.prime_basis
    }

    pub const fn period_monzo(&self) -> [i32; 5] {
        self.period_monzo
    }

    pub const fn generator_monzo(&self) -> [i32; 5] {
        self.generator_monzo
    }

    pub fn comma_monzos(&self) -> &[[i32; 5]] {
        &self.comma_monzos
    }

    pub fn subgroup_basis_monzos(&self) -> &[[i32; 5]] {
        &self.subgroup_basis_monzos
    }

    pub fn canonical_mapping(&self) -> &str {
        &self.canonical_mapping
    }

    pub const fn prime_limit(&self) -> u8 {
        self.prime_limit
    }

    pub fn fingerprint(&self) -> &TemperamentFingerprint {
        &self.fingerprint
    }
}

fn canonical_mapping_is_valid(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) || !value.starts_with("[[") || !value.ends_with("]]")
    {
        return false;
    }
    let body = &value[2..value.len() - 2];
    let mut rows = body.split("];[");
    let first = rows.next();
    let second = rows.next();
    if rows.next().is_some() {
        return false;
    }
    [first, second].into_iter().all(|row| {
        row.is_some_and(|row| {
            let cells: Vec<&str> = row.split(',').collect();
            cells.len() == 5
                && cells.iter().all(|cell| {
                    cell.parse::<i32>()
                        .is_ok_and(|parsed| parsed.to_string() == *cell)
                })
        })
    })
}

fn append_monzo(out: &mut String, monzo: [i32; 5]) {
    for (index, value) in monzo.into_iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write!(out, "{value}").expect("writing to String cannot fail");
    }
}

fn append_monzo_list(out: &mut String, monzos: &[[i32; 5]]) {
    for (index, monzo) in monzos.iter().copied().enumerate() {
        if index != 0 {
            out.push(';');
        }
        append_monzo(out, monzo);
    }
}

fn canonical_definition_identity(
    prime_basis: [u8; 5],
    period_monzo: [i32; 5],
    generator_monzo: [i32; 5],
    comma_monzos: &[[i32; 5]],
    subgroup_basis_monzos: &[[i32; 5]],
    canonical_mapping: &str,
    prime_limit: u8,
) -> String {
    let mut out = String::from("melo-dt-definition/v1|basis=");
    append_monzo(&mut out, prime_basis.map(i32::from));
    out.push_str("|period=");
    append_monzo(&mut out, period_monzo);
    out.push_str("|generator=");
    append_monzo(&mut out, generator_monzo);
    out.push_str("|commas=");
    append_monzo_list(&mut out, comma_monzos);
    out.push_str("|subgroup=");
    append_monzo_list(&mut out, subgroup_basis_monzos);
    write!(
        out,
        "|mapping={canonical_mapping}|prime_limit={prime_limit}"
    )
    .expect("writing to String cannot fail");
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct DtSnapshot {
    schema_version: u16,
    revision: u64,
    definition: DtDefinition,
    tuning: DtTuning,
    fingerprint: TemperamentFingerprint,
    effective_sequence: u64,
}

impl DtSnapshot {
    pub fn new(
        schema_version: u16,
        revision: u64,
        definition: DtDefinition,
        tuning: DtTuning,
        effective_sequence: u64,
    ) -> Result<Self> {
        if schema_version != NATIVE_SCHEMA_VERSION {
            return Err(DomainError::new(DomainReason::SchemaVersionUnknown { value: schema_version }));
        }
        if revision == 0 {
            return Err(DomainError::new(DomainReason::RevisionZero));
        }
        let fingerprint = definition.fingerprint().clone();
        Ok(Self {
            schema_version,
            revision,
            definition,
            tuning,
            fingerprint,
            effective_sequence,
        })
    }

    pub fn from_received(
        schema_version: u16,
        revision: u64,
        definition: DtDefinition,
        tuning: DtTuning,
        effective_sequence: u64,
        transmitted_sha256: [u8; 32],
    ) -> Result<Self> {
        if definition.fingerprint().sha256 != transmitted_sha256 {
            return Err(DomainError::new(DomainReason::FingerprintMismatch));
        }
        Self::new(
            schema_version,
            revision,
            definition,
            tuning,
            effective_sequence,
        )
    }

    pub const fn schema_version(&self) -> u16 {
        self.schema_version
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn definition(&self) -> &DtDefinition {
        &self.definition
    }

    pub const fn tuning(&self) -> DtTuning {
        self.tuning
    }

    pub fn fingerprint(&self) -> &TemperamentFingerprint {
        &self.fingerprint
    }

    pub const fn effective_sequence(&self) -> u64 {
        self.effective_sequence
    }

    /// Whether `prepared` is this state as an instrument prepared it.
    /// Preparation may keep the period, the generator and the reference tone
    /// as binary64 or use their exact binary32 projection. It may not
    /// substitute another state, revision, or temperament.
    pub fn is_prepared_as(&self, prepared: &DtSnapshot) -> bool {
        let same_precision = |wanted: f64, got: f64| got == wanted || got == f64::from(wanted as f32);
        let a = &self.tuning;
        let b = &prepared.tuning;
        self.schema_version == prepared.schema_version
            && self.revision == prepared.revision
            && self.definition == prepared.definition
            && self.fingerprint == prepared.fingerprint
            && self.effective_sequence == prepared.effective_sequence
            && a.tone_diamond_x() == b.tone_diamond_x()
            && a.tone_diamond_y() == b.tone_diamond_y()
            && [
                (a.period_cents(), b.period_cents()),
                (a.generator_cents(), b.generator_cents()),
                (a.reference_tone_hz(), b.reference_tone_hz()),
            ]
            .into_iter()
            .all(|(wanted, got)| same_precision(wanted, got))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportEventKind {
    NoteStart,
    NoteEnd,
    Expression,
    Snapshot,
    Reset,
    Panic,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportEvent {
    sequence: u64,
    kind: ExportEventKind,
    voice_id: Option<VoiceId>,
    lattice: Option<LatticePoint>,
    sounding_pitch: Option<SoundingPitch>,
    strength: Option<f32>,
    expression: Option<ExpressionSnapshot>,
    snapshot_revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerLane {
    LifeCycle,
    Continuous,
    Configuration,
}

impl ExportEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn note_start(
        sequence: u64,
        voice_id: VoiceId,
        lattice: LatticePoint,
        sounding_pitch: SoundingPitch,
        strength: f32,
        expression: ExpressionSnapshot,
        snapshot_revision: u64,
    ) -> Result<Self> {
        if !strength.is_finite() || !NOTE_STRENGTHS.contains(&strength) {
            return Err(DomainError::new(DomainReason::note_strength_out_of_range(strength)));
        }
        Ok(Self {
            sequence,
            kind: ExportEventKind::NoteStart,
            voice_id: Some(voice_id),
            lattice: Some(lattice),
            sounding_pitch: Some(sounding_pitch),
            strength: Some(strength),
            expression: Some(expression),
            snapshot_revision,
        })
    }

    pub const fn note_end(sequence: u64, voice_id: VoiceId, snapshot_revision: u64) -> Self {
        Self {
            sequence,
            kind: ExportEventKind::NoteEnd,
            voice_id: Some(voice_id),
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision,
        }
    }

    pub const fn expression_update(
        sequence: u64,
        expression: ExpressionSnapshot,
        snapshot_revision: u64,
    ) -> Self {
        Self {
            sequence,
            kind: ExportEventKind::Expression,
            voice_id: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: Some(expression),
            snapshot_revision,
        }
    }

    pub const fn snapshot(sequence: u64, snapshot_revision: u64) -> Self {
        Self {
            sequence,
            kind: ExportEventKind::Snapshot,
            voice_id: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision,
        }
    }

    pub const fn reset(sequence: u64, snapshot_revision: u64) -> Self {
        Self {
            sequence,
            kind: ExportEventKind::Reset,
            voice_id: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision,
        }
    }

    pub const fn panic(sequence: u64, snapshot_revision: u64) -> Self {
        Self {
            sequence,
            kind: ExportEventKind::Panic,
            voice_id: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision,
        }
    }

    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    pub const fn kind(&self) -> ExportEventKind {
        self.kind
    }

    pub const fn voice_id(&self) -> Option<VoiceId> {
        self.voice_id
    }

    pub const fn lattice(&self) -> Option<LatticePoint> {
        self.lattice
    }

    pub const fn sounding_pitch(&self) -> Option<SoundingPitch> {
        self.sounding_pitch
    }

    pub const fn strength(&self) -> Option<f32> {
        self.strength
    }

    pub const fn expression(&self) -> Option<ExpressionSnapshot> {
        self.expression
    }

    pub const fn snapshot_revision(&self) -> u64 {
        self.snapshot_revision
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SchedulerPolicy {
    life_cycle_capacity: usize,
    continuous_slots: usize,
    configuration_capacity: usize,
    reserved_release_capacity: usize,
    preferred_rate: f32,
    maximum_rate: f32,
    minimum_spacing: u64,
    maximum_burst: u16,
    unchanged_threshold: f32,
}

impl SchedulerPolicy {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        life_cycle_capacity: usize,
        continuous_slots: usize,
        configuration_capacity: usize,
        reserved_release_capacity: usize,
        preferred_rate: f32,
        maximum_rate: f32,
        minimum_spacing: u64,
        maximum_burst: u16,
        unchanged_threshold: f32,
    ) -> Result<Self> {
        let refuse = |reason| Err(DomainError::new(reason));
        for (name, capacity) in [
            ("life_cycle_capacity", life_cycle_capacity),
            ("continuous_slots", continuous_slots),
            ("configuration_capacity", configuration_capacity),
            ("reserved_release_capacity", reserved_release_capacity),
        ] {
            if capacity == 0 {
                return refuse(DomainReason::SchedulerCapacityZero { name });
            }
        }
        if reserved_release_capacity >= life_cycle_capacity {
            return refuse(DomainReason::SchedulerReleaseReserveNotSmaller {
                reserved_release_capacity,
                life_cycle_capacity,
            });
        }
        if !preferred_rate.is_finite() || preferred_rate <= 0.0 {
            return refuse(DomainReason::SchedulerRateNotPositive { name: "preferred_rate", value: preferred_rate });
        }
        if !maximum_rate.is_finite() {
            return refuse(DomainReason::SchedulerRateNotPositive { name: "maximum_rate", value: maximum_rate });
        }
        if maximum_rate < preferred_rate {
            return refuse(DomainReason::SchedulerMaximumRateBelowPreferred { preferred_rate, maximum_rate });
        }
        if maximum_burst == 0 {
            return refuse(DomainReason::SchedulerBurstZero);
        }
        if !unchanged_threshold.is_finite() || unchanged_threshold < 0.0 {
            return refuse(DomainReason::SchedulerUnchangedThresholdInvalid { value: unchanged_threshold });
        }
        Ok(Self {
            life_cycle_capacity,
            continuous_slots,
            configuration_capacity,
            reserved_release_capacity,
            preferred_rate,
            maximum_rate,
            minimum_spacing,
            maximum_burst,
            unchanged_threshold,
        })
    }

    pub const fn reserved_release_capacity(self) -> usize {
        self.reserved_release_capacity
    }

    pub const fn unchanged_threshold(self) -> f32 {
        self.unchanged_threshold
    }
}

#[derive(Debug)]
struct Ring<T, const N: usize> {
    entries: [Option<T>; N],
    head: usize,
    len: usize,
}

impl<T, const N: usize> Ring<T, N> {
    fn new() -> Self {
        Self {
            entries: std::array::from_fn(|_| None),
            head: 0,
            len: 0,
        }
    }

    fn len(&self) -> usize {
        self.len
    }

    fn push(&mut self, value: T) -> std::result::Result<(), T> {
        if self.len == N {
            return Err(value);
        }
        let index = (self.head + self.len) % N;
        self.entries[index] = Some(value);
        self.len += 1;
        Ok(())
    }

    #[allow(dead_code)]
    fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let value = self.entries[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        value
    }
}

#[derive(Debug)]
struct ContinuousEntry {
    key: u64,
    event: ExportEvent,
}

#[derive(Debug)]
pub struct ExportScheduler<const L: usize, const C: usize, const G: usize> {
    policy: SchedulerPolicy,
    life_cycle: Ring<ExportEvent, L>,
    continuous: [Option<ContinuousEntry>; C],
    configuration: Ring<ExportEvent, G>,
    coalesced_count: u64,
    dropped_count: u64,
    suppressed_count: u64,
}

impl<const L: usize, const C: usize, const G: usize> ExportScheduler<L, C, G> {
    pub fn new(policy: SchedulerPolicy) -> Result<Self> {
        if policy.life_cycle_capacity != L
            || policy.continuous_slots != C
            || policy.configuration_capacity != G
        {
            return Err(DomainError::new(DomainReason::SchedulerStorageMismatch));
        }
        Ok(Self {
            policy,
            life_cycle: Ring::new(),
            continuous: std::array::from_fn(|_| None),
            configuration: Ring::new(),
            coalesced_count: 0,
            dropped_count: 0,
            suppressed_count: 0,
        })
    }

    pub fn enqueue_note_start(&mut self, event: ExportEvent) -> Result<()> {
        if event.kind != ExportEventKind::NoteStart {
            return Err(DomainError::new(DomainReason::NoteStartLaneWrongEvent));
        }
        if self.life_cycle.len() >= L - self.policy.reserved_release_capacity() {
            self.dropped_count += 1;
            return Err(DomainError::new(DomainReason::ReleaseReserveReached));
        }
        self.life_cycle.push(event).map_err(|_| {
            DomainError::new(DomainReason::LifeCycleQueueFull)
        })
    }

    pub fn enqueue_release(&mut self, event: ExportEvent) -> Result<()> {
        if !matches!(
            event.kind,
            ExportEventKind::NoteEnd | ExportEventKind::Reset | ExportEventKind::Panic
        ) {
            return Err(DomainError::new(DomainReason::ReleaseLaneWrongEvent));
        }
        self.life_cycle.push(event).map_err(|_| {
            self.dropped_count += 1;
            DomainError::new(DomainReason::ReleaseCapacityViolated)
        })
    }

    pub fn enqueue_continuous(&mut self, key: u64, event: ExportEvent) -> Result<()> {
        if event.kind != ExportEventKind::Expression {
            return Err(DomainError::new(DomainReason::ContinuousLaneWrongEvent));
        }
        if let Some(entry) = self
            .continuous
            .iter_mut()
            .flatten()
            .find(|entry| entry.key == key)
        {
            if expression_change(entry.event.expression, event.expression)
                <= self.policy.unchanged_threshold()
            {
                self.suppressed_count += 1;
                return Ok(());
            }
            entry.event = event;
            self.coalesced_count += 1;
            return Ok(());
        }
        if let Some(slot) = self.continuous.iter_mut().find(|entry| entry.is_none()) {
            *slot = Some(ContinuousEntry { key, event });
            return Ok(());
        }
        self.dropped_count += 1;
        Err(DomainError::new(DomainReason::ContinuousSlotsFull))
    }

    pub fn enqueue_configuration(&mut self, event: ExportEvent) -> Result<()> {
        if event.kind != ExportEventKind::Snapshot {
            return Err(DomainError::new(DomainReason::ConfigurationLaneWrongEvent));
        }
        self.configuration.push(event).map_err(|_| {
            self.dropped_count += 1;
            DomainError::new(DomainReason::ConfigurationQueueFull)
        })
    }

    pub fn continuous_len(&self) -> usize {
        self.continuous.iter().flatten().count()
    }

    pub const fn coalesced_count(&self) -> u64 {
        self.coalesced_count
    }

    pub const fn dropped_count(&self) -> u64 {
        self.dropped_count
    }

    pub const fn suppressed_count(&self) -> u64 {
        self.suppressed_count
    }

    pub fn take_continuous(&mut self, key: u64) -> Option<ExportEvent> {
        let slot = self
            .continuous
            .iter_mut()
            .find(|entry| entry.as_ref().is_some_and(|entry| entry.key == key))?;
        slot.take().map(|entry| entry.event)
    }
}

fn expression_change(first: Option<ExpressionSnapshot>, second: Option<ExpressionSnapshot>) -> f32 {
    match (first, second) {
        (Some(first), Some(second)) => [
            (first.arousal - second.arousal).abs(),
            (first.blue_axis - second.blue_axis).abs(),
            (first.motion_vibrato_intensity - second.motion_vibrato_intensity).abs(),
            (first.tremolo_intensity - second.tremolo_intensity).abs(),
        ]
        .into_iter()
        .fold(0.0, f32::max),
        _ => f32::INFINITY,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPhase {
    Inactive,
    Configuring,
    Active,
    Draining,
    Recovering,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq)]
struct ActiveVoice {
    voice_id: VoiceId,
    lattice: LatticePoint,
    sounding_pitch: SoundingPitch,
    snapshot_revision: u64,
}

#[derive(Debug)]
pub struct ExportState<const V: usize> {
    phase: ExportPhase,
    active_snapshot: Option<DtSnapshot>,
    pending_snapshot: Option<DtSnapshot>,
    active_voices: [Option<ActiveVoice>; V],
    last_expression: ExpressionSnapshot,
    last_sequence: Option<u64>,
}

impl<const V: usize> ExportState<V> {
    pub fn new(last_expression: ExpressionSnapshot) -> Self {
        Self {
            phase: ExportPhase::Inactive,
            active_snapshot: None,
            pending_snapshot: None,
            active_voices: std::array::from_fn(|_| None),
            last_expression,
            last_sequence: None,
        }
    }

    pub fn stage_snapshot(&mut self, snapshot: DtSnapshot) -> Result<()> {
        if self
            .active_snapshot
            .as_ref()
            .is_some_and(|active| snapshot.revision <= active.revision)
        {
            return Err(DomainError::new(DomainReason::RevisionNotNewerThanCurrent));
        }
        if self
            .pending_snapshot
            .as_ref()
            .is_some_and(|pending| snapshot.revision <= pending.revision)
        {
            return Err(DomainError::new(DomainReason::RevisionNotNewerThanPending));
        }
        self.pending_snapshot = Some(snapshot);
        Ok(())
    }

    pub fn commit_staged_snapshot(&mut self) -> Result<()> {
        let snapshot = self.pending_snapshot.take().ok_or_else(|| {
            DomainError::new(DomainReason::NoSnapshotStaged)
        })?;
        self.active_snapshot = Some(snapshot);
        self.phase = ExportPhase::Active;
        Ok(())
    }

    pub fn active_snapshot(&self) -> Option<&DtSnapshot> {
        self.active_snapshot.as_ref()
    }

    pub fn pending_snapshot(&self) -> Option<&DtSnapshot> {
        self.pending_snapshot.as_ref()
    }

    pub const fn phase(&self) -> ExportPhase {
        self.phase
    }

    pub fn active_voice_count(&self) -> usize {
        self.active_voices.iter().flatten().count()
    }

    pub const fn last_expression(&self) -> ExpressionSnapshot {
        self.last_expression
    }

    pub const fn last_sequence(&self) -> Option<u64> {
        self.last_sequence
    }

    pub fn apply_event(&mut self, event: &ExportEvent) -> Result<()> {
        if let Some(last_sequence) = self.last_sequence {
            if last_sequence.checked_add(1) != Some(event.sequence) {
                return Err(DomainError::new(DomainReason::SequenceGap));
            }
        }
        let result = match event.kind {
            ExportEventKind::NoteStart => {
                let voice_id = event.voice_id.ok_or_else(|| {
                    DomainError::new(DomainReason::NoteStartVoiceMissing)
                })?;
                if self
                    .active_voices
                    .iter()
                    .flatten()
                    .any(|voice| voice.voice_id == voice_id)
                {
                    return Err(DomainError::new(DomainReason::VoiceAlreadyActive));
                }
                let slot = self
                    .active_voices
                    .iter_mut()
                    .find(|slot| slot.is_none())
                    .ok_or_else(|| {
                        DomainError::new(DomainReason::VoiceTableFull { max: V })
                    })?;
                *slot = Some(ActiveVoice {
                    voice_id,
                    lattice: event.lattice.ok_or_else(|| {
                        DomainError::new(DomainReason::NoteStartLatticeMissing)
                    })?,
                    sounding_pitch: event.sounding_pitch.ok_or_else(|| {
                        DomainError::new(DomainReason::NoteStartPitchMissing)
                    })?,
                    snapshot_revision: event.snapshot_revision,
                });
                if let Some(expression) = event.expression {
                    self.last_expression = expression;
                }
                Ok(())
            }
            ExportEventKind::NoteEnd => {
                let voice_id = event.voice_id.ok_or_else(|| {
                    DomainError::new(DomainReason::NoteEndVoiceMissing)
                })?;
                let slot = self
                    .active_voices
                    .iter_mut()
                    .find(|slot| {
                        slot.as_ref()
                            .is_some_and(|voice| voice.voice_id == voice_id)
                    })
                    .ok_or_else(|| {
                        DomainError::new(DomainReason::NoteEndUnmatched)
                    })?;
                *slot = None;
                Ok(())
            }
            ExportEventKind::Expression => {
                self.last_expression = event.expression.ok_or_else(|| {
                    DomainError::new(DomainReason::ExpressionMissing)
                })?;
                Ok(())
            }
            ExportEventKind::Snapshot | ExportEventKind::Reset | ExportEventKind::Panic => Ok(()),
        };
        if result.is_ok() {
            self.last_sequence = Some(event.sequence);
        }
        result
    }
}
