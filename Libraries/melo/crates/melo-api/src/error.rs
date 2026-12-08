// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The error every `melo-api` function returns when it refuses a request
//! (`KERN-003`: `melo-api` returns codes and data; apps write the sentences a
//! person reads).

use serde_json::Value;
use std::fmt;

/// Declares every [`ApiErrorCode`] in one place. Each entry states the
/// variant, the code text, the names of its fields in order and one doc
/// sentence saying when the Kernel gives the code. [`ApiErrorCode::all`]
/// lists the entries, and the owner's table of codes is printed from it, so a
/// code cannot exist without appearing in that table.
macro_rules! api_error_codes {
    ($(#[doc = $doc:literal] $variant:ident = $text:literal [$($field:literal),* $(,)?];)*) => {
        /// One reason `melo-api` refuses a request. The code text has the form
        /// `area.subject.reason`; values that differ from case to case are
        /// fields of the [`ApiError`], never part of the code.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ApiErrorCode {
            $(#[doc = $doc] $variant,)*
        }

        impl ApiErrorCode {
            /// Every code, in declaration order.
            pub fn all() -> &'static [ApiErrorCode] {
                &[$(ApiErrorCode::$variant,)*]
            }

            /// The code text, for example `layout.pane.out_of_range`.
            pub fn text(self) -> &'static str {
                match self {
                    $(ApiErrorCode::$variant => $text,)*
                }
            }

            /// The names of the code's fields, in order.
            pub fn field_names(self) -> &'static [&'static str] {
                match self {
                    $(ApiErrorCode::$variant => &[$($field),*],)*
                }
            }

            /// When the Kernel gives the code: one sentence.
            pub fn description(self) -> &'static str {
                match self {
                    $(ApiErrorCode::$variant => $doc.trim(),)*
                }
            }
        }
    };
}

api_error_codes! {
    // Area: JSON replies and instrument layout. A reply the Kernel cannot write, the staff guide and the instrument pane.
    /// The Kernel could not write its reply as JSON.
    JsonReplyUnwritable = "json.reply.unwritable" ["detail"];

    /// A bound of the staff-guide extent (`name` is `lower_cents` or `upper_cents`) is not a finite number.
    LayoutStaffGuideBoundNotFinite = "layout.staff_guide_bound.not_finite" ["name"];
    /// A bound of the staff-guide extent (`name` is `lower_cents` or `upper_cents`) is outside the cents the guide accepts.
    LayoutStaffGuideBoundOutOfRange = "layout.staff_guide_bound.out_of_range" ["name", "value", "min", "max"];
    /// The staff-guide extent, upper bound less lower bound, is not more than `min` or is more than `max` cents.
    LayoutStaffGuideSpanOutOfRange = "layout.staff_guide_span.out_of_range" ["value", "min", "max"];
    /// The button spacing of the staff guide's canonical button-field could not be computed.
    LayoutStaffGuideSpacingUnusable = "layout.staff_guide.spacing_unusable" [];
    /// The button outline of the staff guide's canonical button-field could not be computed.
    LayoutStaffGuideContourUnusable = "layout.staff_guide.contour_unusable" [];
    /// The staff heights of the first three notes give no map from the button-field to the staff.
    LayoutStaffGuideBasisDegenerate = "layout.staff_guide.basis_degenerate" [];
    /// The staff state's period is not a positive height on the staff.
    LayoutStaffGuidePeriodNotPositive = "layout.staff_guide.period_not_positive" [];

    /// A pane dimension or calibration (`name` is `width`, `height`, `px_per_mm` or `finger_width_mm`) is not a finite number.
    LayoutPaneNotFinite = "layout.pane.not_finite" ["name"];
    /// A pane dimension or calibration (`name` is `width`, `height`, `px_per_mm` or `finger_width_mm`) is outside its range.
    LayoutPaneOutOfRange = "layout.pane.out_of_range" ["name", "value", "min", "max"];
    /// The note class and octave asked for at the pane's centre name no note the instrument has.
    LayoutPaneAnchorOutsideRegister = "layout.pane.anchor_outside_register" ["n_gen", "octave"];
    /// The fingertip width in pixels gives no button spacing.
    LayoutPaneFingerWidthUnusable = "layout.pane.finger_width_unusable" ["finger_width_px"];
    /// The pane would hold about `value` buttons, more than `max`.
    LayoutPaneTooManyButtons = "layout.pane.too_many_buttons" ["value", "min", "max"];
    /// The fingertip width in pixels gives no button outline.
    LayoutPaneContourUnusable = "layout.pane.contour_unusable" ["finger_width_px"];

    /// The note list given for a pane's view anchors is not readable JSON of a list of lattice notes.
    LayoutPaneNotesUnreadable = "layout.pane_notes.unreadable" ["line", "column", "detail"];

    /// The pane layout given for a touch is not readable JSON of a pane layout.
    LayoutPaneLayoutUnreadable = "layout.pane_layout.unreadable" ["line", "column", "detail"];
    /// The pane layout given for a touch is longer than `max` bytes.
    LayoutPaneLayoutTooLarge = "layout.pane_layout.too_large" ["value", "min", "max"];
    /// The pane layout given for a touch holds more than `max` buttons.
    LayoutPaneLayoutTooManyButtons = "layout.pane_layout.too_many_buttons" ["value", "min", "max"];
    /// The fingertip width in pixels stated in the pane layout gives no reach.
    LayoutPaneLayoutFingerWidthUnusable = "layout.pane_layout.finger_width_unusable" ["finger_width_px"];
    /// The outline of the button at `index` in the pane layout is not the canonical outline.
    LayoutPaneLayoutContourNotCanonical = "layout.pane_layout.contour_not_canonical" ["index"];
    /// A coordinate of the touch (`name` is `x` or `y`) is not a finite number.
    LayoutContactNotFinite = "layout.contact.not_finite" ["name"];

    // Area: staff. Staff reading, placement, key changes and the MusicXML staff-state.
    /// A staff request (a disposable staff state with its spelled initial reference and relative history) is not readable JSON of a staff request.
    StaffRequestUnreadable = "staff.request.unreadable" ["line", "column", "detail"];
    /// A stored staff configuration is not readable JSON of a reference-free staff configuration.
    StaffConfigurationUnreadable = "staff.configuration.unreadable" ["line", "column", "detail"];
    /// A list of dated staff configurations is not readable JSON.
    StaffConfigurationsUnreadable = "staff.configurations.unreadable" ["line", "column", "detail"];
    /// A reference timeline (the initial pitch name and its relative key changes) is not readable JSON.
    StaffReferenceTimelineUnreadable = "staff.reference_timeline.unreadable" ["line", "column", "detail"];
    /// An exact score time is not readable JSON of a score time.
    StaffScoreTimeUnreadable = "staff.score_time.unreadable" ["line", "column", "detail"];
    /// A list of continuous tuning curves is not readable JSON.
    StaffTuningCurvesUnreadable = "staff.tuning_curves.unreadable" ["line", "column", "detail"];
    /// A melody is not readable JSON of a melody.
    StaffMelodyUnreadable = "staff.melody.unreadable" ["line", "column", "detail"];
    /// A list of melody spans for a songwide tonic-ambit is not readable JSON.
    StaffMelodySpansUnreadable = "staff.melody_spans.unreadable" ["line", "column", "detail"];
    /// The current note given for a nearest-pitch search is not readable JSON of a note.
    StaffCurrentNoteUnreadable = "staff.current_note.unreadable" ["line", "column", "detail"];
    /// A notehead class is not readable JSON of a notehead class.
    StaffNoteheadClassUnreadable = "staff.notehead_class.unreadable" ["line", "column", "detail"];
    /// A tonic-ambit token is not `tonic-bounded` or `tonic-centered`.
    StaffTonicAmbitTokenUnreadable = "staff.tonic_ambit_token.unreadable" ["line", "column", "detail"];
    /// Frame options are not readable JSON of frame options.
    StaffFrameOptionsUnreadable = "staff.frame_options.unreadable" ["line", "column", "detail"];
    /// A list of section frames is not readable JSON.
    StaffSectionFramesUnreadable = "staff.section_frames.unreadable" ["line", "column", "detail"];
    /// A conventional pitch name is not readable JSON of a pitch name's step, alteration and octave.
    StaffSpelledPitchUnreadable = "staff.spelled_pitch.unreadable" ["line", "column", "detail"];
    /// A lattice interval is not readable JSON of a period and generator count.
    StaffIntervalVectorUnreadable = "staff.interval_vector.unreadable" ["line", "column", "detail"];

    /// The staff's generator is not a finite number of cents.
    StaffGeneratorNotFinite = "staff.generator.not_finite" [];
    /// The staff's period is not 1200 cents.
    StaffPeriodNot1200 = "staff.period.not_1200" ["value"];
    /// A note's period count `n_per` places its register outside the supported range.
    StaffRegisterOutOfRange = "staff.register.out_of_range" ["n_per"];
    /// A conventional pitch names more than one MeloPresto note under the state; `matches` lists them as `[nPer, nGen]`.
    StaffConventionalPitchAmbiguous = "staff.conventional_pitch.ambiguous" ["matches"];
    /// No MeloPresto note under the state continues the frequency exactly.
    StaffContinuationImpossible = "staff.continuation.impossible" ["frequency_hz"];

    /// A displayed staff span is non-finite, inverted or outside lattice range.
    StaffDisplaySpanInvalid = "staff.display_span.invalid" ["lower", "upper"];
    /// The staff extent's lower endpoint is above its upper endpoint.
    StaffExtentLowerAboveUpper = "staff.extent.lower_above_upper" [];
    /// A declared instrument range's low key is above its high key.
    StaffInstrumentRangeInverted = "staff.instrument_range.inverted" ["low_key", "high_key"];
    /// A key of a declared instrument range (`name` is `low_key` or `high_key`) is outside the MIDI keys 0 to 127; the Score bridge crate gives it, where the range becomes MIDI keys.
    StaffInstrumentRangeKeyOutOfRange = "staff.instrument_range.key_out_of_range" ["name", "value", "min", "max"];
    /// The centre of a declared instrument range names no note of the catalogue.
    StaffInstrumentRangeCentreUnnamed = "staff.instrument_range.centre_unnamed" [];

    /// The text is not an interval expression such as `M6`, `-M6` or `P8 + M6`.
    StaffIntervalUnreadable = "staff.interval.unreadable" ["text"];
    /// A pitch name's letter is not A to G or its alteration is more than double. `path` names where the value sits in the JSON document that held it (for example `reference_timeline.initial` or `tunings[2].at`; empty for the document itself), and is null when no document held it.
    StaffPitchNameSpellingOutOfRange = "staff.pitch_name.spelling_out_of_range" ["step", "alter", "path"];
    /// A pitch name's octave gives no finite positive frequency. `path` names where the value sits in the JSON document that held it (for example `reference_timeline.initial` or `tunings[2].at`; empty for the document itself), and is null when no document held it.
    StaffPitchNameOctaveNoFrequency = "staff.pitch_name.octave_no_frequency" ["octave", "path"];
    /// The alteration of a pitch name at a lattice point leaves the 32-bit range.
    StaffPitchNameAlterationOverflow = "staff.pitch_name.alteration_overflow" ["value", "min", "max"];
    /// The octave of a pitch name at a lattice point leaves the 32-bit range.
    StaffPitchNameOctaveOverflow = "staff.pitch_name.octave_overflow" ["value", "min", "max"];
    /// A coordinate (`name` is `n_per` or `n_gen`) of the displacement between two pitch names leaves the 32-bit range.
    StaffPitchDisplacementOutOfRange = "staff.pitch_displacement.out_of_range" ["name", "value", "min", "max"];
    /// The tuning a key change is applied under is not finite with a positive period.
    StaffCurrentTuningInvalid = "staff.current_tuning.invalid" ["generator_cents", "period_cents"];
    /// A coordinate (`name` is `n_per` or `n_gen`) of a sum or difference of key-change intervals leaves the 32-bit range.
    StaffRelativeIntervalOutOfRange = "staff.relative_interval.out_of_range" ["name", "value", "min", "max"];
    /// The key changes lead to a Reference Pitch with no finite positive frequency.
    StaffRelativeChangeNoFrequency = "staff.relative_change.no_frequency" ["frequency_hz"];
    /// A score time is outside the curve interval it is measured in.
    StaffScoreTimeOutsideCurve = "staff.score_time.outside_curve" ["at", "start", "end"];
    /// The sum of two exact score times does not fit.
    StaffScoreTimeOverflow = "staff.score_time.overflow" [];
    /// A score time has a negative numerator or a zero denominator. `path` names where the value sits in the JSON document that held it (for example `reference_timeline.initial` or `tunings[2].at`; empty for the document itself), and is null when no document held it.
    StaffScoreTimeInvalid = "staff.score_time.invalid" ["numerator", "denominator", "path"];
    /// A key change is not after the previous key change, or not after the start. `path` names where the value sits in the JSON document that held it (for example `reference_timeline.initial` or `tunings[2].at`; empty for the document itself), and is null when no document held it.
    StaffKeyChangeNotIncreasing = "staff.key_change.not_increasing" ["at", "path"];
    /// A key change has the zero interval. `path` names where the value sits in the JSON document that held it (for example `reference_timeline.initial` or `tunings[2].at`; empty for the document itself), and is null when no document held it.
    StaffKeyChangeZeroInterval = "staff.key_change.zero_interval" ["at", "path"];
    /// A key change was asked for at score time zero, where the initial pitch name sets the key.
    StaffKeyChangeAtStart = "staff.key_change.at_start" [];
    /// A key change was asked for at or before the source state's own score time.
    StaffKeyChangeNoPrecedingPosition = "staff.key_change.no_preceding_position" [];
    /// The two states of a key-change comparison start from different initial references.
    StaffKeyChangeTimelinesDiffer = "staff.key_change.timelines_differ" [];
    /// The key-change target's generator coordinate leaves the 32-bit range.
    StaffKeyChangeTargetOutOfRange = "staff.key_change.target_out_of_range" ["value", "min", "max"];
    /// The initial tuning is not finite with a positive period.
    StaffInitialTuningInvalid = "staff.initial_tuning.invalid" ["generator_cents", "period_cents"];
    /// A tuning change is not after the previous one.
    StaffTuningChangeNotIncreasing = "staff.tuning_change.not_increasing" ["at"];
    /// A tuning change is not finite with a positive period.
    StaffTuningChangeInvalid = "staff.tuning_change.invalid" ["at", "generator_cents", "period_cents"];
    /// The Reference Pitch has no finite positive frequency.
    StaffReferenceNoFrequency = "staff.reference.no_frequency" ["frequency_hz"];
    /// An edit of a staff state changed its effective Reference Pitch, which changes only through the initial reference or a relative key change.
    StaffReferenceNotAssignable = "staff.reference.not_assignable" [];
    /// A tonic and mode need an initial Re0 spelling no pitch name has.
    StaffTonicReSpellingOutOfRange = "staff.tonic.re_spelling_out_of_range" ["tonic", "mode_rotation"];
    /// A staff has no configuration.
    StaffConfigurationsEmpty = "staff.configurations.empty" [];
    /// The first staff configuration is not at score time zero.
    StaffConfigurationsFirstNotAtZero = "staff.configurations.first_not_at_zero" ["at"];
    /// Staff configuration `index` is not after the previous one.
    StaffConfigurationsNotIncreasing = "staff.configurations.not_increasing" ["index", "at"];
    /// A change indicator was asked for between boundaries that are not adjacent boundaries of one timeline.
    StaffChangeIndicatorBoundariesNotAdjacent = "staff.change_indicator.boundaries_not_adjacent" [];
    /// The staff configuration's tuning is not the timeline's tuning at its score time.
    StaffConfigurationDisagreesWithTuning = "staff.configuration.disagrees_with_tuning" ["at"];

    /// A tuning curve does not end after it starts.
    StaffTuningCurveDurationNotPositive = "staff.tuning_curve.duration_not_positive" ["start", "end"];
    /// Tuning curve `index` overlaps the one before it or comes before it.
    StaffTuningCurveOverlap = "staff.tuning_curve.overlap" ["index"];
    /// Tuning curve `index` does not start at the tuning that governs its start.
    StaffTuningCurveStartOffTuning = "staff.tuning_curve.start_off_tuning" ["index"];
    /// A discrete tuning at `at` inside tuning curve `index` is not on the curve.
    StaffTuningCurveContradicted = "staff.tuning_curve.contradicted" ["index", "at"];
    /// A generator-tuning trajectory has no segment.
    StaffTrajectoryEmpty = "staff.trajectory.empty" [];
    /// Trajectory segment `index` has a duration that is not positive.
    StaffTrajectorySegmentDurationNotPositive = "staff.trajectory_segment.duration_not_positive" ["index", "value"];
    /// Trajectory segment `index` has a start or end that is not a finite number of cents.
    StaffTrajectorySegmentCentsNotFinite = "staff.trajectory_segment.cents_not_finite" ["index"];
    /// Control point `control` of trajectory segment `index` is not normalized.
    StaffTrajectorySegmentControlNotNormalized = "staff.trajectory_segment.control_not_normalized" ["index", "control"];
    /// Trajectory segment `index + 1` does not start where segment `index` ends.
    StaffTrajectorySegmentNotContiguous = "staff.trajectory_segment.not_contiguous" ["index", "expected", "found"];
    /// Trajectory segments `index` and `index + 1` do not meet at the same cents.
    StaffTrajectorySegmentCentsDiscontinuous = "staff.trajectory_segment.cents_discontinuous" ["index"];
    /// A score time in divisions is outside the trajectory.
    StaffTrajectoryTimeOutsideSpan = "staff.trajectory.time_outside_span" ["divisions"];
    /// The whole-work tuning was retuned while explicit tuning curves exist.
    StaffRetuneCurvesPresent = "staff.retune.curves_present" [];

    /// A coordinate of a transposed note leaves the 32-bit range.
    StaffTranspositionOutOfRange = "staff.transposition.out_of_range" ["value", "min", "max"];
    /// A ratio-line extent names a ratio that is not a canonical ratio-line.
    StaffRatioExtentRatioNotCanonical = "staff.ratio_extent.ratio_not_canonical" ["text"];
    /// A ratio-line extent's upper line is not above its lower line.
    StaffRatioExtentHeightNotPositive = "staff.ratio_extent.height_not_positive" ["lower_cents", "upper_cents"];
    /// A melody note lies outside the ratio-line extent.
    StaffRatioExtentNoteOutside = "staff.ratio_extent.note_outside" ["n_per", "n_gen", "cents", "lower_cents", "upper_cents"];
    /// Extra coverage lies outside the ratio-line extent.
    StaffRatioExtentCoverageOutside = "staff.ratio_extent.coverage_outside" ["cents", "lower_cents", "upper_cents"];
    /// Extra coverage `index` is not a finite number of cents.
    StaffExtraCentsNotFinite = "staff.extra_cents.not_finite" ["index"];
    /// The frame option `min_band_periods` is below its minimum.
    StaffFrameOptionsMinBandPeriodsOutOfRange = "staff.frame_options.min_band_periods_out_of_range" ["value", "min", "max"];
    /// A tonic-ambit analysis was asked for an empty melody.
    StaffTonicAmbitMelodyEmpty = "staff.tonic_ambit.melody_empty" [];
    /// Reserved diagnostic from older producers. Melody width cannot invalidate tonic ambit.
    StaffTonicAmbitAmbitusTooWide = "staff.tonic_ambit.ambitus_too_wide" ["periods"];
    /// A lattice identity needs more than a double alteration to be spelled.
    StaffSpellingIdentityAlterationOutOfRange = "staff.spelling.identity_alteration_out_of_range" ["n_per", "n_gen", "alter"];
    /// A conventional key number has no conventional spelling.
    StaffSpellingKeyNumberUnspellable = "staff.spelling.key_number_unspellable" ["key_number"];
    /// A conventional key number's spelling needs more than a double alteration.
    StaffSpellingKeyNumberAlterationOutOfRange = "staff.spelling.key_number_alteration_out_of_range" ["key_number", "alter"];
    /// A note's sounding frequency is not a positive finite number.
    StaffSoundingFrequencyNotPositive = "staff.sounding_frequency.not_positive" ["frequency_hz"];
    /// A note's sounding pitch has a conventional key number outside the MIDI keys 0 to 127; the Score bridge crate gives it, where the key number becomes a MIDI key.
    StaffSoundingPitchMidiKeyOutOfRange = "staff.sounding_pitch.midi_key_out_of_range" ["n_per", "n_gen", "value", "min", "max"];
    /// The period coordinate of a spelled note leaves the 32-bit range.
    StaffSpelledNotePeriodOutOfRange = "staff.spelled_note.period_out_of_range" ["value", "min", "max"];
    /// The generator coordinate of a spelled note leaves the 32-bit range.
    StaffSpelledNoteClassOutOfRange = "staff.spelled_note.class_out_of_range" ["value", "min", "max"];
    /// A coordinate of a reframed note leaves the 32-bit range.
    StaffReframedNoteOutOfRange = "staff.reframed_note.out_of_range" ["value", "min", "max"];
    /// The tonic's spelling needs more than a double alteration.
    StaffTonicSpellingAlterationOutOfRange = "staff.tonic_spelling.alteration_out_of_range" ["value", "min", "max"];
    /// A section's frame segment is not a finite interval with its upper end above its lower end.
    StaffSectionFrameIntervalInvalid = "staff.section_frame.interval_invalid" ["lower_cents", "upper_cents"];
    /// Frame alignment was asked for with no visible coverage.
    StaffFrameAlignmentCoverageEmpty = "staff.frame_alignment.coverage_empty" [];
    /// A songwide tonic-ambit analysis was given no span.
    StaffSongwideAmbitSpansEmpty = "staff.songwide_ambit.spans_empty" [];
    /// Span `index` of a songwide tonic-ambit analysis has zero duration.
    StaffSongwideAmbitSpanDurationZero = "staff.songwide_ambit.span_duration_zero" ["index"];
    /// No span of a songwide tonic-ambit analysis has a melody note.
    StaffSongwideAmbitMelodyEmpty = "staff.songwide_ambit.melody_empty" [];
    /// The mode-change arrow ties between up and down, and the Kernel does not invent a tie-break.
    StaffModeChangeArrowTie = "staff.mode_change_arrow.tie" [];
    /// A mode rotation is outside 0 to 6.
    StaffModeRotationOutOfRange = "staff.mode_rotation.out_of_range" ["value", "min", "max"];

    /// A vocal role (`text`) is not soprano, alto, tenor or bass.
    StaffVocalRoleUnknown = "staff.vocal_role.unknown" ["text"];

    // Area: sound and tuning. MeloPresto Sounds, the sound-production component and tuning.
    /// A MeloPresto Sound's text is not readable JSON of a MeloPresto Sound.
    SoundFileUnreadable = "sound.file.unreadable" ["line", "column", "detail"];
    /// A body's text is not readable JSON of a body.
    SoundBodyFileUnreadable = "sound.body_file.unreadable" ["line", "column", "detail"];
    /// A temperament's text is not readable JSON of a temperament.
    SoundTemperamentFileUnreadable = "sound.temperament_file.unreadable" ["line", "column", "detail"];
    /// The sound-library text (every temperament, body and MeloPresto Sound file an app hands the Kernel) is not readable JSON.
    SoundLibraryTextUnreadable = "sound.library_text.unreadable" ["line", "column", "detail"];
    /// A list or member of the sound-library text is missing or is not text: `name` is `temperaments`, `bodies` or `sounds`, or a sound's `file_name` or `text`.
    SoundLibraryTextMemberInvalid = "sound.library_text.member_invalid" ["name"];
    /// A MeloPresto Sound could not be written.
    SoundFileUnwritable = "sound.file.unwritable" ["detail"];
    /// A MeloPresto Sound breaks the MeloPresto Sound rules; `faults` lists each fault as `{code, fields, message}`.
    SoundFileInvalid = "sound.file.invalid" ["faults"];
    /// A number of a MeloPresto Sound at `path` is written as a list (2032's `[value, ramp]` form) and not as a number.
    SoundValueWrittenAsList = "sound.value.written_as_list" ["path"];
    /// A text value of a MeloPresto Sound at `path` is empty.
    SoundValueMissing = "sound.value.missing" ["path"];
    /// A MeloPresto Sound's envelope at `path` (`exciter.bow` or `exciter.noise`) is all zeros: the sound leaves it out.
    SoundEnvelopeMissing = "sound.envelope.missing" ["path"];
    /// A number of a MeloPresto Sound or a live parameter at `path` is not finite.
    SoundValueNotFinite = "sound.value.not_finite" ["path"];
    /// A number of a MeloPresto Sound, or a value handed to a live parameter, at `path` is not finite or is outside `min..=max`; for a Tone Diamond point outside the diamond, `path` is `tuning.tone_diamond.x` and `min..=max` is the diamond's width at the point's `y`.
    SoundValueOutOfRange = "sound.value.out_of_range" ["path", "value", "min", "max"];
    /// A number of a MeloPresto Sound at `path` is larger than the number at `other_path`, which bounds it.
    SoundValueExceedsOther = "sound.value.exceeds_other" ["path", "value", "other_path", "other"];
    /// A prime-limit code at `path` is not one of the codes `min..=max`.
    SoundPrimeLimitOutOfRange = "sound.prime_limit.out_of_range" ["path", "value", "min", "max"];
    /// A Tone Diamond coordinate at `path` is outside `min..=max`; for `x` the range is the diamond's width at the stated `y`.
    SoundToneDiamondOutOfRange = "sound.tone_diamond.out_of_range" ["path", "value", "min", "max"];
    /// The temperament `name` stated at `path` is not in the MeloPresto Sound library, when a library is handed to the sound-production component (`path` is `sounds[i].tuning.temperament` for the sound at position `i` of the list), when a live or prepared sound is adopted (`path` is `tuning.temperament`), or when the live sound's temperament is set.
    SoundTemperamentUnknown = "sound.temperament.unknown" ["path", "name"];
    /// The body `name` stated at `path` is not in the MeloPresto Sound library and is not `(none)`, when a library is handed to the sound-production component (`path` is `sounds[i].body.model`), when an instrument is prepared or a live or prepared sound is adopted (`path` is `body.model`), or when the live sound's body is set.
    SoundBodyUnknown = "sound.body.unknown" ["path", "name"];
    /// A temperament does not state `prime_map_11limit` as two rows of at least three whole numbers.
    SoundTemperamentPrimeMapShape = "sound.temperament.prime_map_shape" ["temperament"];
    /// A temperament's prime map has a period row and a generator row that are not independent.
    SoundTemperamentPrimeMapRowsDependent = "sound.temperament.prime_map_rows_dependent" ["temperament"];
    /// A temperament's prime map has a comma that involves neither the prime 3 nor the prime 5.
    SoundTemperamentPrimeMapCommaUnusable = "sound.temperament.prime_map_comma_unusable" ["temperament"];
    /// A temperament has no `prime_map_11limit` from which its exact mapping is read.
    SoundTemperamentMappingMissing = "sound.temperament.mapping_missing" [];
    /// A temperament's `prime_map_11limit` is not two rows of five whole numbers.
    SoundTemperamentMappingShape = "sound.temperament.mapping_shape" [];
    /// A temperament has no `comma_5limit`.
    SoundTemperamentCommaMissing = "sound.temperament.comma_missing" [];
    /// A temperament's `comma_5limit` does not hold three whole numbers.
    SoundTemperamentCommaShape = "sound.temperament.comma_shape" ["length"];
    /// No temperament of the sound library has a tuning snapshot's exact definition (its canonical mapping, and a comma among the snapshot's commas), so the sound-production component cannot be prepared with the snapshot.
    SoundTemperamentNoExactMatch = "sound.temperament.no_exact_match" [];
    /// No temperament is loaded, so no note has just-intonation pitches.
    SoundTemperamentNoneLoaded = "sound.temperament.none_loaded" [];
    /// No MeloPresto Sound instrument is loaded.
    SoundInstrumentNoneLoaded = "sound.instrument.none_loaded" [];
    /// No loaded MeloPresto Sound has the name `name`.
    SoundInstrumentUnknown = "sound.instrument.unknown" ["name"];
    /// The instrument still sounds `count` voices, so it cannot be prepared.
    SoundInstrumentVoicesActive = "sound.instrument.voices_active" ["count"];
    /// The sample rate is not finite or is outside `min..=max` Hz.
    SoundSampleRateOutOfRange = "sound.sample_rate.out_of_range" ["value", "min", "max"];
    /// The master gain is not finite or is below zero.
    SoundMasterGainInvalid = "sound.master_gain.invalid" ["value"];
    /// A prepared tuning number (`name` is `generator`, `period` or `reference`) is not finite or is outside `min..=max`.
    SoundPreparedTuningOutOfRange = "sound.prepared_tuning.out_of_range" ["name", "value", "min", "max"];
    /// The text `text` names no exciter mode.
    SoundExciterModeUnknown = "sound.exciter_mode.unknown" ["text"];
    /// The Arousal component parameter `id` is not one the sound-production component has.
    SoundArousalComponentUnknown = "sound.arousal_component.unknown" ["id"];
    /// The live parameter `id` is not a number parameter of the sound-production component.
    SoundParameterUnknown = "sound.parameter.unknown" ["id"];

    /// The period is not finite or is not above zero cents.
    TuningPeriodNotPositive = "tuning.period.not_positive" ["value"];
    /// The generator is not finite or is below zero cents.
    TuningGeneratorNegative = "tuning.generator.negative" ["value"];
    /// The Reference Pitch frequency is not finite or is not above zero Hz.
    TuningReferenceNotPositive = "tuning.reference.not_positive" ["value"];
    /// A Tone Diamond coordinate (`name` is `x` or `y`) is not finite or is outside `min..=max`.
    TuningToneDiamondOutOfRange = "tuning.tone_diamond.out_of_range" ["name", "value", "min", "max"];
    /// The Tone Diamond point is inside both coordinate ranges but outside the diamond.
    TuningToneDiamondOutsideDiamond = "tuning.tone_diamond.outside_diamond" ["x", "y"];
    /// The 2032 note index `note` is outside the 2032 note table.
    TuningNoteOutsideTable = "tuning.note.outside_table" ["note"];
    /// A lattice coordinate (`name` is `n_per` or `n_gen`) is outside `min..=max`.
    TuningLatticeOutOfRange = "tuning.lattice.out_of_range" ["name", "value", "min", "max"];
    /// Two Blue Axis class maps name the generator class `n_gen`.
    TuningBlueAxisMapDuplicateClass = "tuning.blue_axis_map.duplicate_class" ["n_gen"];
    /// The Blue Axis tempered center of class `n_gen` is not finite.
    TuningBlueAxisMapCenterNotFinite = "tuning.blue_axis_map.center_not_finite" ["n_gen"];
    /// The Blue Axis class `n_gen` has fewer than two alignment points.
    TuningBlueAxisMapTooFewAlignments = "tuning.blue_axis_map.too_few_alignments" ["n_gen"];
    /// A Blue Axis alignment position of class `n_gen` is not finite or is outside `min..=max`.
    TuningBlueAxisMapPositionOutOfRange = "tuning.blue_axis_map.position_out_of_range" ["n_gen", "value", "min", "max"];
    /// The Blue Axis alignment positions of class `n_gen` do not strictly ascend.
    TuningBlueAxisMapPositionsNotAscending = "tuning.blue_axis_map.positions_not_ascending" ["n_gen"];
    /// A Blue Axis ratio target `num`/`den` of class `n_gen` has a zero term.
    TuningBlueAxisMapRatioInvalid = "tuning.blue_axis_map.ratio_invalid" ["n_gen", "num", "den"];
    /// A captured real-time tuning's revision or effective sequence is not later than the prior snapshot's.
    TuningSnapshotStale = "tuning.snapshot.stale" ["revision", "prior_revision", "effective_sequence", "prior_effective_sequence"];
    /// A stated tuning state's temperament (its mapping and comma) is not the temperament given.
    TuningStatedStateTemperamentMismatch = "tuning.stated_state.temperament_mismatch" [];
    /// The fundamental given for a note's partials is not a finite positive frequency.
    TuningStatedStateFundamentalNotPositive = "tuning.stated_state.fundamental_not_positive" ["value"];

    // Area: real-time and MIDI. The real-time export, the phone-link session, MIDI and OSC.
    // The real-time export's refusals (`melo_realtime_export::DomainReason`, one code per reason).
    /// A sounding frequency (`value`, in hertz) is not a finite positive number.
    RealtimeFrequencyNotPositive = "realtime.frequency.not_positive" ["value"];
    /// An expression value (`name` is `arousal`, `blue_axis`, `motion_vibrato_intensity` or `tremolo_intensity`) is not finite or lies outside its range.
    RealtimeExpressionOutOfRange = "realtime.expression.out_of_range" ["name", "value", "min", "max"];
    /// A temperament definition's informative name is empty.
    RealtimeDefinitionNameEmpty = "realtime.definition.name_empty" [];
    /// A temperament definition's prime basis is not 2, 3, 5, 7, 11 in that order.
    RealtimeDefinitionPrimeBasisUnsupported = "realtime.definition.prime_basis_unsupported" [];
    /// The temperament definition's prime limit (`value`) is not 5, 7 or 11.
    RealtimePrimeLimitOutOfDomain = "realtime.prime_limit.out_of_domain" ["value"];
    /// A temperament definition has no comma.
    RealtimeDefinitionCommaMissing = "realtime.definition.comma_missing" [];
    /// A temperament definition's canonical mapping is empty.
    RealtimeDefinitionMappingEmpty = "realtime.definition.mapping_empty" [];
    /// A temperament definition's canonical mapping is not two rows of five whole numbers.
    RealtimeDefinitionMappingMalformed = "realtime.definition.mapping_malformed" [];
    /// The tuning snapshot's schema version (`value`) is not one the Kernel reads.
    RealtimeMessageVersionUnknown = "realtime.message_version.unknown" ["value"];
    /// A tuning snapshot's revision is zero.
    RealtimeSnapshotRevisionZero = "realtime.snapshot.revision_zero" [];
    /// A transmitted temperament fingerprint does not match the exact definition it is sent with; `protocol` names the link that refused.
    RealtimeFingerprintMismatch = "realtime.fingerprint.mismatch" ["protocol"];
    /// A note strength is not finite or lies outside `min` to `max`.
    RealtimeNoteStrengthOutOfRange = "realtime.note_strength.out_of_range" ["value", "min", "max"];
    /// A capacity of the real-time export's scheduler policy (`name` is `life_cycle_capacity`, `continuous_slots`, `configuration_capacity` or `reserved_release_capacity`) is zero.
    RealtimeSchedulerCapacityZero = "realtime.scheduler_capacity.zero" ["name"];
    /// The scheduler policy's release reserve is not smaller than its life-cycle capacity.
    RealtimeSchedulerReleaseReserveNotSmaller = "realtime.scheduler_release_reserve.not_smaller" ["reserved_release_capacity", "life_cycle_capacity"];
    /// A rate of the scheduler policy (`name` is `preferred_rate` or `maximum_rate`), `value` events a second, is not a finite positive number.
    RealtimeSchedulerRateNotPositive = "realtime.scheduler_rate.not_positive" ["name", "value"];
    /// The scheduler policy's maximum rate is below its preferred rate.
    RealtimeSchedulerMaximumRateBelowPreferred = "realtime.scheduler_maximum_rate.below_preferred" ["preferred_rate", "maximum_rate"];
    /// The scheduler policy's maximum burst is zero.
    RealtimeSchedulerBurstZero = "realtime.scheduler_burst.zero" [];
    /// The scheduler policy's unchanged-value threshold, `value`, is not finite or is negative.
    RealtimeSchedulerUnchangedThresholdInvalid = "realtime.scheduler_unchanged_threshold.invalid" ["value"];
    /// The scheduler policy's capacities are not the scheduler's fixed storage.
    RealtimeSchedulerPolicyStorageMismatch = "realtime.scheduler_policy.storage_mismatch" [];
    /// The scheduler's note-start lane was given another kind of event.
    RealtimeNoteStartLaneWrongEvent = "realtime.note_start_lane.wrong_event" [];
    /// The scheduler's release lane was given an event that is not a release.
    RealtimeReleaseLaneWrongEvent = "realtime.release_lane.wrong_event" [];
    /// The scheduler's continuous lane was given an event that is not an expression.
    RealtimeContinuousLaneWrongEvent = "realtime.continuous_lane.wrong_event" [];
    /// The scheduler's configuration lane was given an event that is not a snapshot.
    RealtimeConfigurationLaneWrongEvent = "realtime.configuration_lane.wrong_event" [];
    /// A note start would use the life-cycle capacity reserved for releases.
    RealtimeLifeCycleQueueReserveReached = "realtime.life_cycle_queue.reserve_reached" [];
    /// The scheduler's life-cycle queue is full.
    RealtimeLifeCycleQueueFull = "realtime.life_cycle_queue.full" [];
    /// A release found the capacity reserved for releases used up.
    RealtimeReleaseReserveExhausted = "realtime.release_reserve.exhausted" [];
    /// The scheduler's continuous latest-value slots are full.
    RealtimeContinuousSlotsFull = "realtime.continuous_slots.full" [];
    /// The scheduler's configuration queue is full.
    RealtimeConfigurationQueueFull = "realtime.configuration_queue.full" [];
    /// A tuning snapshot's revision is not newer than the active snapshot's.
    RealtimeRevisionNotNewerThanCurrent = "realtime.revision.not_newer_than_current" [];
    /// A tuning snapshot's revision is not newer than the pending snapshot's.
    RealtimeRevisionNotNewerThanPending = "realtime.revision.not_newer_than_pending" [];
    /// No complete validated tuning snapshot is staged.
    RealtimeSnapshotIncomplete = "realtime.snapshot.incomplete" [];
    /// An event's sequence number is duplicated, stale or leaves a gap, so the events are out of order; `protocol` names the link that refused.
    RealtimeSequenceGap = "realtime.sequence.gap" ["protocol"];
    /// A message carries a tuning revision older than the one in force; `protocol` names the link that refused.
    RealtimeRevisionStale = "realtime.revision.stale" ["protocol"];
    /// A note start has no voice identity.
    RealtimeNoteStartVoiceMissing = "realtime.note_start.voice_missing" [];
    /// A note start names a voice identity that is already active.
    RealtimeVoiceAlreadyActive = "realtime.voice.already_active" [];
    /// Every voice is in use, so a new note cannot start; `protocol` names the link that refused and `max` is the number of voices it holds at once.
    RealtimeVoiceCapacityExhausted = "realtime.voice_capacity.exhausted" ["protocol", "max"];
    /// A note start has no lattice identity.
    RealtimeNoteStartLatticeMissing = "realtime.note_start.lattice_missing" [];
    /// A note start has no sounding pitch.
    RealtimeNoteStartPitchMissing = "realtime.note_start.pitch_missing" [];
    /// A note end has no voice identity.
    RealtimeNoteEndVoiceMissing = "realtime.note_end.voice_missing" [];
    /// A note end matches no active voice; `protocol` names the link that refused.
    RealtimeNoteOffUnmatched = "realtime.note_off.unmatched" ["protocol"];
    /// An expression event has no expression snapshot.
    RealtimeExpressionEventSnapshotMissing = "realtime.expression_event.snapshot_missing" [];
    // Refusals written in `melo-api` about tuning snapshots.
    /// The transmitted fingerprint's algorithm version or canonical identity disagrees with the exact definition.
    RealtimeFingerprintIdentityMismatch = "realtime.fingerprint.identity_mismatch" [];
    /// The prepared tuning snapshot is not the requested state, revision or temperament.
    RealtimePreparedSnapshotDiffers = "realtime.prepared_snapshot.differs" [];
    /// A voice token is zero; voice tokens start at one.
    RealtimeVoiceTokenZero = "realtime.voice_token.zero" [];
    /// The mapping text of the conformance definition does not end a matrix.
    RealtimeConformanceMappingUnterminated = "realtime.conformance_mapping.unterminated" ["text"];
    /// The mapping text of the conformance definition has no final entry.
    RealtimeConformanceMappingNoFinalEntry = "realtime.conformance_mapping.no_final_entry" ["text"];
    /// The final entry of the conformance definition's mapping text is not an integer.
    RealtimeConformanceMappingEntryNotInteger = "realtime.conformance_mapping.entry_not_integer" ["text"];
    // The platform dispatch session (`RealtimePlatformSession`).
    /// The platform session's voice limit (`value`) is less than `min`.
    RealtimePlatformVoicesOutOfRange = "realtime.platform_voices.out_of_range" ["value", "min", "max"];
    /// The platform session's queue capacity (`value`) cannot hold a note start and its reserved release.
    RealtimePlatformQueueCapacityOutOfRange = "realtime.platform_queue_capacity.out_of_range" ["value", "min", "max"];
    /// The platform session was asked for the output mode `Unavailable`.
    RealtimePlatformModeUnavailable = "realtime.platform_mode.unavailable" [];
    /// The platform session is already connected.
    RealtimePlatformSessionAlreadyConnected = "realtime.platform_session.already_connected" [];
    /// The platform session is disconnected.
    RealtimePlatformSessionDisconnected = "realtime.platform_session.disconnected" [];
    /// A prepared voice lacks its start packets or its release packets.
    RealtimePlatformVoicePacketsMissing = "realtime.platform_voice.packets_missing" [];
    /// The voice is already active in the platform session.
    RealtimePlatformVoiceAlreadyActive = "realtime.platform_voice.already_active" ["voice_id"];
    /// The voice is not active in the platform session.
    RealtimePlatformVoiceNotActive = "realtime.platform_voice.not_active" ["voice_id"];
    /// The platform session already holds `max` active voices.
    RealtimePlatformVoicesFull = "realtime.platform_voices.full" ["max"];
    /// The platform session's queue of `capacity` cannot reserve the release of a new voice.
    RealtimePlatformQueueReleaseUnreservable = "realtime.platform_queue.release_unreservable" ["capacity"];
    /// The platform session's queue of `capacity` is full.
    RealtimePlatformQueueFull = "realtime.platform_queue.full" ["capacity"];
    /// An expression update holds no packets.
    RealtimePlatformExpressionPacketsMissing = "realtime.platform_expression.packets_missing" [];

    // The MIDI codecs' refusals (`melo_midi::MidiError`, one code per variant).
    /// The note's accidental lies outside the accidental banks MIDI can carry.
    MidiAccidentalBankOverflow = "midi.accidental_bank.overflow" [];
    /// The MIDI connection is closed.
    MidiTransportDisconnected = "midi.transport.disconnected" [];
    /// The MIDI message is incomplete.
    MidiMessageIncomplete = "midi.message.incomplete" [];
    /// The MIDI message's integrity check does not match its contents.
    MidiIntegrityMismatch = "midi.integrity.mismatch" [];
    /// A MIDI identifier is outside its allowed range.
    MidiIdentityInvalid = "midi.identity.invalid" [];
    /// The MIDI message is malformed.
    MidiMessageInvalid = "midi.message.invalid" [];
    /// The MIDI note number names no single lattice note.
    MidiInverseUndefined = "midi.inverse.undefined" [];
    /// The pitch is outside the range the MIDI message can carry.
    MidiNoteOutOfRange = "midi.note.out_of_range" [];
    /// A publishable organization identity is required for this MIDI output.
    MidiOrganizationIdentityMissing = "midi.organization_identity.missing" [];
    /// A bounded MIDI queue or buffer is full; `max` is its bound, counted as the queue counts (packets, bytes or entries).
    MidiQueueFull = "midi.queue.full" ["max"];
    /// The MIDI exchange timed out.
    MidiExchangeTimedOut = "midi.exchange.timed_out" [];
    // The native MIDI 2.0 port (`NativeMidi2Port`) and the SysEx8 decoder.
    /// A received packet's message type (`message_type`) is neither a MIDI 2.0 channel voice message nor SysEx8.
    MidiUmpTypeUnsupported = "midi.ump.type_unsupported" ["message_type"];
    /// The received bytes end inside a Universal MIDI Packet that starts at `offset`.
    MidiUmpTruncated = "midi.ump.truncated" ["offset"];
    /// The native MIDI port still has active voices and cannot prepare a new state.
    MidiNativePortVoicesActive = "midi.native_port.voices_active" [];
    /// The native MIDI port has not been prepared with a profile and state.
    MidiNativePortNotPrepared = "midi.native_port.not_prepared" [];
    /// The native MIDI port is prepared but holds no tuning snapshot.
    MidiNativePortStateMissing = "midi.native_port.state_missing" [];
    /// A live tuning update changes the temperament definition, which needs a new MIDI-CI preparation.
    MidiNativePortDefinitionChanged = "midi.native_port.definition_changed" [];
    /// A native tuning update's revision or sequence is not newer than the port's.
    MidiNativeTuningStale = "midi.native_tuning.stale" [];
    /// A native MIDI event's state revision is not the port's current revision.
    MidiNativeEventRevisionStale = "midi.native_event.revision_stale" [];
    /// A native MIDI event's sequence number is not newer than the last one sent.
    MidiNativeEventSequenceStale = "midi.native_event.sequence_stale" [];
    /// A native MIDI event lacks the field `name` that its kind needs.
    MidiNativeEventFieldMissing = "midi.native_event.field_missing" ["name"];
    /// The native note codec does not encode events of `kind`.
    MidiNativeEventKindUnsupported = "midi.native_event.kind_unsupported" ["kind"];
    /// The native MIDI receiver committed a tuning but holds none.
    MidiNativeReceiverTuningMissing = "midi.native_receiver.tuning_missing" [];
    /// The native MIDI receiver committed a note start but holds no voice in `voice`.
    MidiNativeReceiverVoiceMissing = "midi.native_receiver.voice_missing" ["voice"];
    // The MIDI-CI (MIDI Capability Inquiry) phone-link session (`NativeMidiCi`).
    /// The MUID (MIDI Unique Identifier) `muid` is in the reserved range.
    MidiCiMuidReserved = "midi.ci_muid.reserved" ["muid"];
    /// The MIDI-CI peer is not yet known.
    MidiCiPeerUnknown = "midi.ci_peer.unknown" [];
    /// A MIDI-CI message comes from or goes to a different peer.
    MidiCiPeerMismatch = "midi.ci_peer.mismatch" [];
    /// A second phone tried to join a MIDI-CI session that supports one.
    MidiCiPeerSecond = "midi.ci_peer.second" [];
    /// The MIDI-CI peer lacks Profile Configuration or Property Exchange (`capability_flags` as received).
    MidiCiPeerCapabilitiesMissing = "midi.ci_peer.capabilities_missing" ["capability_flags"];
    /// A discovery reply is addressed to another initiator.
    MidiCiDiscoveryOtherInitiator = "midi.ci_discovery.other_initiator" [];
    /// The private MeloPresto profile is not enabled, or Property Exchange is not agreed.
    MidiCiProfileNotReady = "midi.ci_profile.not_ready" [];
    /// The peer does not list the private MeloPresto profile.
    MidiCiProfileUnsupportedByPeer = "midi.ci_profile.unsupported_by_peer" [];
    /// The peer's Property Exchange major version (`value`) is not 0.
    MidiCiPropertyExchangeVersionUnsupported = "midi.ci_property_exchange.version_unsupported" ["value"];
    /// No exact temperament definition has been exchanged over MIDI-CI.
    MidiCiDefinitionNotExchanged = "midi.ci_definition.not_exchanged" [];
    /// The song's temperament definition differs from the one agreed over MIDI-CI.
    MidiCiDefinitionDiffers = "midi.ci_definition.differs" [];
    /// Only the initiator of a MIDI-CI session sends the definition.
    MidiCiDefinitionNotInitiator = "midi.ci_definition.not_initiator" [];
    /// A definition request is already waiting for its acknowledgement.
    MidiCiDefinitionRequestPending = "midi.ci_definition.request_pending" [];
    /// The temperament definition is `value` bytes, more than the negotiated `max`.
    MidiCiDefinitionTooLarge = "midi.ci_definition.too_large" ["value", "min", "max"];
    /// A definition arrived before the profile was enabled and Property Exchange agreed.
    MidiCiDefinitionBeforeProfile = "midi.ci_definition.before_profile" [];
    /// The definition body received over MIDI-CI is not readable JSON of a temperament definition.
    MidiCiDefinitionUnreadable = "midi.ci_definition.unreadable" ["line", "column", "detail"];
    /// A Property Exchange header received over MIDI-CI is not readable JSON.
    MidiCiHeaderUnreadable = "midi.ci_header.unreadable" ["line", "column", "detail"];
    /// The Property Exchange header names a resource other than the MeloPresto definition.
    MidiCiResourceUnsupported = "midi.ci_resource.unsupported" [];
    /// The Property Exchange header names a mutual encoding other than Mcoded7.
    MidiCiEncodingUnsupported = "midi.ci_encoding.unsupported" [];
    /// A definition acknowledgement arrived with no request waiting.
    MidiCiAcknowledgementUnsolicited = "midi.ci_acknowledgement.unsolicited" [];
    /// A definition acknowledgement answers another request.
    MidiCiAcknowledgementStale = "midi.ci_acknowledgement.stale" [];
    /// The peer answered the definition request with a status (`status`) other than 200.
    MidiCiAcknowledgementRefused = "midi.ci_acknowledgement.refused" ["status"];
    /// A definition acknowledgement is not a single chunk.
    MidiCiAcknowledgementNotSingleChunk = "midi.ci_acknowledgement.not_single_chunk" [];
    /// The received MIDI-CI bytes (`length`) are not a whole number of 8-byte packets.
    MidiCiStreamMisaligned = "midi.ci_stream.misaligned" ["length"];
    /// The received MIDI-CI bytes are `value` long, more than `max`.
    MidiCiStreamTooLarge = "midi.ci_stream.too_large" ["value", "min", "max"];

    // The OSC (Open Sound Control) codecs' refusals (`melo_osc::OscError`, one code per variant).
    /// The bounded OSC datagram queue is full.
    OscQueueBackpressure = "osc.queue.backpressure" [];
    /// The OSC tuning state reuses a revision with different contents.
    OscRevisionConflicting = "osc.revision.conflicting" [];
    /// The OSC address is malformed.
    OscAddressInvalid = "osc.address.invalid" [];
    /// The OSC packet is malformed.
    OscPacketInvalid = "osc.packet.invalid" [];
    /// An OSC string argument is malformed or holds an unsupported value.
    OscStringInvalid = "osc.string.invalid" [];
    /// The note's generator count is outside the range OSC carries.
    OscLatticeOutOfScope = "osc.lattice.out_of_scope" [];
    /// The OSC message is larger than its datagram allows.
    OscMessageTooLarge = "osc.message.too_large" [];
    /// No OSC tuning state has been received.
    OscStateMissing = "osc.state.missing" [];
    /// The OSC packet uses a nonstandard type tag or a bundle.
    OscTypeTagNonstandard = "osc.type_tag.nonstandard" [];

    // Area: theory, labels, chord, song and MusicXML. Note classes, labels, scales, chords, songs and MusicXML reading.
    /// A note class (`value` is its nGen) lies outside the note classes MeloPresto names, `min` to `max`.
    TheoryNoteClassOutOfScope = "theory.note_class.out_of_scope" ["value", "min", "max"];
    /// The octave number of the note at (`n_per`, `n_gen`) has no 32-bit integer value.
    TheoryOctaveNumberOverflow = "theory.octave_number.overflow" ["n_per", "n_gen"];
    /// The note of note class `n_gen` in octave `octave` has no 32-bit integer period count.
    TheoryNoteOctaveOverflow = "theory.note.octave_overflow" ["n_gen", "octave"];
    /// The interval label `text` names no MeloPresto interval.
    TheoryIntervalLabelUnknown = "theory.interval_label.unknown" ["text"];
    /// The triad quality `text` is not major, minor, diminished or augmented.
    TheoryTriadQualityUnknown = "theory.triad_quality.unknown" ["text"];
    /// A scale was given no steps.
    TheoryScaleEmpty = "theory.scale.empty" [];
    /// Step `index` of a scale is a unison.
    TheoryScaleStepUnison = "theory.scale_step.unison" ["index"];
    /// The steps of a scale sum to the lattice vector (`n_per`, `n_gen`), not to one period.
    TheoryScaleNotClosed = "theory.scale.not_closed" ["n_per", "n_gen"];
    /// The interval labels given as JSON are not readable JSON of a list of labels.
    TheoryIntervalLabelsJsonUnreadable = "theory.interval_labels_json.unreadable" ["line", "column", "detail"];
    /// The interval-stack given as JSON is not readable JSON of a list of interval names.
    TheoryIntervalStackJsonUnreadable = "theory.interval_stack_json.unreadable" ["line", "column", "detail"];

    /// No note-label pack has the id `pack_id`.
    LabelsPackUnknown = "labels.pack.unknown" ["pack_id"];
    /// The built-in note-label pack `pack_id` breaks the rules of a pack.
    LabelsPackInvalid = "labels.pack.invalid" ["pack_id"];
    /// The built-in note-label pack `pack_id` is not readable JSON.
    LabelsPackUnreadable = "labels.pack.unreadable" ["pack_id"];
    /// The note-label pack `pack_id` has no label for the note class `name`.
    LabelsLabelMissing = "labels.label.missing" ["pack_id", "name"];

    /// The large or small step count of an isotone staff, or of a staff's MOS embedding, is zero.
    LayoutIsotoneLaneStepCountZero = "layout.isotone_lane.step_count_zero" ["large_steps", "small_steps"];
    /// The large and small step counts of an isotone staff, or of a staff's MOS embedding, have a common factor.
    LayoutIsotoneLaneStepCountsNotCoprime = "layout.isotone_lane.step_counts_not_coprime" ["large_steps", "small_steps"];
    /// The period of an isotone staff, or the period a staff's MOS embedding is projected at, `value` cents, is not finite or not greater than zero.
    LayoutIsotoneLanePeriodInvalid = "layout.isotone_lane.period_invalid" ["value"];
    /// The generator of an isotone staff, or the generator a staff's MOS embedding is projected at, `value` cents, is not finite.
    LayoutIsotoneLaneGeneratorNotFinite = "layout.isotone_lane.generator_not_finite" ["value"];
    /// The coincidence tolerance of an isotone staff, or the one a staff's MOS embedding is projected with, `value`, is not finite or is negative.
    LayoutIsotoneLaneCoincidenceEpsilonInvalid = "layout.isotone_lane.coincidence_epsilon_invalid" ["value"];
    /// The hex-field geometry functions accept only hexagonal buttons, not `shape`.
    LayoutHexFieldShapeUnsupported = "layout.hex_field.shape_unsupported" ["shape"];
    /// A number of the hex-field description (`path` names it) is not finite.
    LayoutHexFieldValueNotFinite = "layout.hex_field_value.not_finite" ["path"];
    /// A number of the hex-field description (`path` names it), `value`, is not greater than zero.
    LayoutHexFieldValueNotPositive = "layout.hex_field_value.not_positive" ["path", "value"];
    /// The hex-field range has its last row before its first row.
    LayoutHexFieldRangeRowsEmpty = "layout.hex_field_range.rows_empty" ["min_row", "max_row"];
    /// The hex-field range has its last column before its first column.
    LayoutHexFieldRangeColumnsEmpty = "layout.hex_field_range.columns_empty" ["min_column", "max_column"];
    /// The hex-field range spans `value` rows, more than `max`.
    LayoutHexFieldRangeTooManyRows = "layout.hex_field_range.too_many_rows" ["value", "min", "max"];
    /// The hex-field range spans `value` columns, more than `max`.
    LayoutHexFieldRangeTooManyColumns = "layout.hex_field_range.too_many_columns" ["value", "min", "max"];
    /// A row or column of the note layout (`name` names it) is outside `min` to `max`.
    LayoutLayoutPositionOutOfRange = "layout.layout_position.out_of_range" ["name", "value", "min", "max"];
    /// The hex-field description given as JSON is not readable JSON of a hex field.
    LayoutHexFieldSpecUnreadable = "layout.hex_field_spec.unreadable" ["line", "column", "detail"];

    /// The chord evidence is not readable JSON of chord evidence.
    ChordEvidenceUnreadable = "chord.evidence.unreadable" ["line", "column", "detail"];
    /// The chord evidence names the schema `schema`, which the Kernel does not know.
    ChordEvidenceSchemaUnknown = "chord.evidence.schema_unknown" ["schema"];
    /// The chord evidence's analysis has no id.
    ChordEvidenceAnalysisIdMissing = "chord.evidence.analysis_id_missing" [];
    /// The chord evidence's analysis has no source object.
    ChordEvidenceAnalysisSourceMissing = "chord.evidence.analysis_source_missing" [];
    /// The chord evidence has no text at `key`.
    ChordEvidenceTextMissing = "chord.evidence.text_missing" ["key"];
    /// The chord evidence has no 32-bit integer where it needs a note coordinate.
    ChordEvidenceIntegerMissing = "chord.evidence.integer_missing" [];
    /// The chord evidence has no list where it needs a chord membership.
    ChordEvidenceMembershipMissing = "chord.evidence.membership_missing" [];
    /// The numerator of the score time `text` is not an integer.
    ChordTimeNumeratorUnreadable = "chord.time_numerator.unreadable" ["text"];
    /// The denominator of the score time `text` is not an integer.
    ChordTimeDenominatorUnreadable = "chord.time_denominator.unreadable" ["text"];
    /// The numerator of a score time, `value`, is outside `min` to `max`.
    ChordTimeNumeratorOutOfRange = "chord.time_numerator.out_of_range" ["value", "min", "max"];
    /// The denominator of a score time, `value`, is outside `min` to `max`.
    ChordTimeDenominatorOutOfRange = "chord.time_denominator.out_of_range" ["value", "min", "max"];
    /// The duration `text` of a chord-evidence interval or note is not greater than zero.
    ChordEvidenceDurationNotPositive = "chord.evidence_duration.not_positive" ["text"];
    /// The performed interval reaches outside its analysis interval.
    ChordPerformedIntervalOutsideAnalysis = "chord.performed_interval.outside_analysis" [];
    /// The given score position `offset` of the chord name is not the start of its evidence interval.
    ChordEvidenceOffsetDiffers = "chord.evidence.offset_differs" ["offset"];
    /// The analysis's notes lack a declared member or addition.
    ChordAnalysisDeclaredToneLost = "chord.analysis.declared_tone_lost" [];
    /// The performed observation has the status `status`, not `score_observed`.
    ChordObservationStatusNotObserved = "chord.observation.status_not_observed" ["status"];
    /// The performed observation has no notes.
    ChordObservationNotesEmpty = "chord.observation.notes_empty" [];
    /// An observed note's height is not finite.
    ChordObservationHeightNotFinite = "chord.observation.height_not_finite" [];
    /// An observed note's note class (`value` is its nGen) is outside `min` to `max`.
    ChordObservationNoteClassOutOfScope = "chord.observation.note_class_out_of_scope" ["value", "min", "max"];
    /// The naming's notes differ from the observed notes.
    ChordNamingMembershipDiffers = "chord.naming.membership_differs" [];
    /// The observation's bass `bass_ngen` is not its lowest note `lowest_ngen`.
    ChordObservationBassNotLowest = "chord.observation.bass_not_lowest" ["bass_ngen", "lowest_ngen"];
    /// The naming's bass `bass_ngen` is not the lowest observed note `lowest_ngen`.
    ChordNamingBassNotLowest = "chord.naming.bass_not_lowest" ["bass_ngen", "lowest_ngen"];
    /// The naming says whether its root `root_ngen` sounds, and the observed notes say otherwise.
    ChordNamingSoundedRootContradicted = "chord.naming.sounded_root_contradicted" ["root_ngen"];
    /// The displayed chord name `name` differs from the naming's name.
    ChordNamingNameDiffers = "chord.naming.name_differs" ["name"];
    /// The displayed chord name `name` differs from the name of the naming's result.
    ChordNamingResultNameDiffers = "chord.naming.result_name_differs" ["name"];
    /// The naming's result is not a named chord.
    ChordNamingResultNotNamed = "chord.naming.result_not_named" [];
    /// The slash bass `bass_ngen` of the chord name is not the observed bass `observed_ngen`.
    ChordSlashBassDiffersFromObserved = "chord.slash_bass.differs_from_observed" ["bass_ngen", "observed_ngen"];
    /// The slash bass `bass_ngen` of the chord name is not the analysis's bass `analysis_ngen`.
    ChordSlashBassDiffersFromAnalysis = "chord.slash_bass.differs_from_analysis" ["bass_ngen", "analysis_ngen"];
    /// The live notes are not readable JSON of a list of live notes.
    ChordLiveNotesUnreadable = "chord.live_notes.unreadable" ["line", "column", "detail"];
    /// A live note's sounding frequency is not finite.
    ChordLiveNoteHeightNotFinite = "chord.live_note.height_not_finite" [];
    /// A live note's sounding frequency, `value`, is not greater than zero.
    ChordLiveNoteHeightNotPositive = "chord.live_note.height_not_positive" ["value"];
    /// An observed note (note class `n_gen`) has no period count to bind it to the live score.
    ChordObservationRegisterMissing = "chord.observation.register_missing" ["n_gen"];

    /// The note-label pack `pack_id` gives no label for the note class `n_gen`, so it cannot write chord names.
    ChordLabelPackClassMissing = "chord.label_pack.class_missing" ["pack_id", "n_gen"];
    /// The note-label pack `pack_id` gives the note class `n_gen` twice, so it cannot write chord names.
    ChordLabelPackClassRepeated = "chord.label_pack.class_repeated" ["pack_id", "n_gen"];
    /// The note-label pack `pack_id` gives the note class `n_gen` an empty label, so it cannot write chord names.
    ChordLabelPackLabelEmpty = "chord.label_pack.label_empty" ["pack_id", "n_gen"];
    /// In the note-label pack `pack_id` the note classes `n_gens` share the label `label`, so a chord name cannot tell them apart.
    ChordLabelPackLabelShared = "chord.label_pack.label_shared" ["pack_id", "label", "n_gens"];
    /// In the note-label pack `pack_id` the label `label` of the note class `n_gen` contains `sign`, a sign of the chord-name grammar or white space.
    ChordLabelPackLabelContainsSign = "chord.label_pack.label_contains_sign" ["pack_id", "n_gen", "label", "sign"];
    /// In the note-label pack `pack_id` the label `label` of the note class `n_gen` ends with a digit, so a numeral written after it would merge with it.
    ChordLabelPackLabelEndsWithDigit = "chord.label_pack.label_ends_with_digit" ["pack_id", "n_gen", "label"];
    /// In the note-label pack `pack_id` labels written one after another, as a documented-unknown chord name writes them, can be read in two ways; `label` is one label involved.
    ChordLabelPackConcatenationAmbiguous = "chord.label_pack.concatenation_ambiguous" ["pack_id", "label"];

    /// The chord name is empty.
    ChordNameEmpty = "chord.name.empty" [];
    /// The chord name starts or ends with white space.
    ChordNameSurroundingBlank = "chord.name.surrounding_blank" [];
    /// The chord name contains the accidental sign `sign` outside any label.
    ChordNameAccidentalSign = "chord.name.accidental_sign" ["sign"];
    /// The chord name has more than one `!`, or a `!` that is not its first character.
    ChordNameSilentRootSignMisplaced = "chord.name.silent_root_sign_misplaced" [];
    /// The chord name uses `~`, which is not the silent-root sign.
    ChordNameSilentRootSignObsolete = "chord.name.silent_root_sign_obsolete" [];
    /// The chord name has more than one slash.
    ChordNameSlashRepeated = "chord.name.slash_repeated" [];
    /// The chord name has more than one `@`.
    ChordNameAtRepeated = "chord.name.at_repeated" [];
    /// The chord name has more than one colon.
    ChordNameColonRepeated = "chord.name.colon_repeated" [];
    /// The text `text` in the chord name's slot `slot` (`analytical_root` or `application_base`) is not a note-class label of the pack.
    ChordNameLabelUnknown = "chord.name.label_unknown" ["slot", "text"];
    /// The text `text` is neither a symmetric shape nor a shape root with a numeral or a tail.
    ChordNameShapeUnreadable = "chord.name.shape_unreadable" ["text"];
    /// The shape root (note class `n_gen`) is not one of the seven naturals.
    ChordNameShapeRootNotNatural = "chord.name.shape_root_not_natural" ["n_gen"];
    /// The numeral `text` after the shape root is not 3, 5, 7, 9, 11 or 13.
    ChordNameNumeralNotStack = "chord.name.numeral_not_stack" ["text"];
    /// The chord name is a bare shape root without a tail.
    ChordNameShapeRootBare = "chord.name.shape_root_bare" [];
    /// The symmetric shape stacks `value` intervals, fewer than `min`.
    ChordNameSymmetricCountTooSmall = "chord.name.symmetric_count_too_small" ["value", "min"];
    /// The chord name's tail has an empty element.
    ChordNameAdjunctEmpty = "chord.name.adjunct_empty" [];
    /// The numeral `text` in the chord name's tail is outside `min` to `max`.
    ChordNameTailDegreeOutOfRange = "chord.name.tail_degree_out_of_range" ["text", "min", "max"];
    /// The chord name's tail holds the note-class label `text`, where a note outside the shape root's mode is written as the interval from the shape root.
    ChordNameSyllableInTail = "chord.name.syllable_in_tail" ["text"];
    /// The element `text` of the chord name's tail is neither a numeral nor an interval name.
    ChordNameAdjunctUnreadable = "chord.name.adjunct_unreadable" ["text"];
    /// The chord name's tail does not ascend by written degree.
    ChordNameTailNotAscending = "chord.name.tail_not_ascending" [];
    /// An element of the chord name's tail names degree `degree`, which the stack already reached.
    ChordNameTailDegreeReached = "chord.name.tail_degree_reached" ["degree"];
    /// An element of the chord name's tail names degree `degree`, the next third of the stack, which the stack numeral `numeral` writes.
    ChordNameTailContinuesStack = "chord.name.tail_continues_stack" ["degree", "numeral"];
    /// The chord name's tail writes as an interval a note that the shape root's mode supplies as degree `degree`.
    ChordNameModalTailAsInterval = "chord.name.modal_tail_as_interval" ["degree"];
    /// The chord name's symmetric shape has no application base.
    ChordNameSymmetricWithoutBase = "chord.name.symmetric_without_base" [];
    /// The chord name's application base is its shape root.
    ChordNameBaseIsShapeRoot = "chord.name.base_is_shape_root" [];
    /// The chord name states the analytical root it would have without `@`.
    ChordNameAnalyticalRootRedundant = "chord.name.analytical_root_redundant" [];
    /// The chord name gives a symmetric shape a bass degree.
    ChordNameSymmetricBassDegree = "chord.name.symmetric_bass_degree" [];
    /// The chord name's bass degree `degree` lands outside the 35 note classes.
    ChordNameBassDegreeOutsideField = "chord.name.bass_degree_outside_field" ["degree"];
    /// The chord name's bass is the note-class label `text`, where an exceptional bass is written as the interval from the shape root.
    ChordNameSyllableAsBass = "chord.name.syllable_as_bass" ["text"];
    /// The chord name's bass `text` is neither a degree from 1 to 7 nor an interval name.
    ChordNameBassUnreadable = "chord.name.bass_unreadable" ["text"];
    /// The chord name's bass interval `text` is not a simple interval.
    ChordNameBassIntervalNotSimple = "chord.name.bass_interval_not_simple" ["text"];
    /// The chord name's bass interval lands at nGen `n_gen`, outside the note classes `min` to `max`.
    ChordNameBassOutsideField = "chord.name.bass_outside_field" ["n_gen", "min", "max"];
    /// The chord name writes as an interval a bass that the shape root's mode supplies as degree `degree`.
    ChordNameModalBassAsInterval = "chord.name.modal_bass_as_interval" ["degree"];
    /// The chord name's silent root is its application base and no bass is stated.
    ChordNameSilentRootNeedsBass = "chord.name.silent_root_needs_bass" [];
    /// The chord name's silent root is its bass.
    ChordNameSilentRootIsBass = "chord.name.silent_root_is_bass" [];
    /// The documented-unknown chord name contains `sign`.
    ChordNameDocumentedUnknownSign = "chord.name.documented_unknown_sign" ["sign"];
    /// The note list `text` of the documented-unknown chord name cannot be read as labels.
    ChordNameDocumentedUnknownUnreadable = "chord.name.documented_unknown_unreadable" ["text"];
    /// The documented-unknown chord name lists fewer than two notes.
    ChordNameDocumentedUnknownTooFew = "chord.name.documented_unknown_too_few" [];
    /// The documented-unknown chord name lists a note twice.
    ChordNameDocumentedUnknownRepeated = "chord.name.documented_unknown_repeated" [];
    /// The documented-unknown chord name does not ascend by generic degree above its bass.
    ChordNameDocumentedUnknownNotAscending = "chord.name.documented_unknown_not_ascending" [];
    /// The chord name's tail names the note class `n_gen`, which the stack or an earlier tail element carries.
    ChordNameTailRepeatsNote = "chord.name.tail_repeats_note" ["n_gen"];
    /// The chord name's construction reaches nGen `n_gen`, outside the note classes `min` to `max`.
    ChordNameOutsideField = "chord.name.outside_field" ["n_gen", "min", "max"];
    /// The chord name marks the analytical root (note class `n_gen`) silent, but its construction sounds it.
    ChordNameSilentRootSounds = "chord.name.silent_root_sounds" ["n_gen"];

    /// The chord-name structure is not readable JSON of a chord-name structure.
    ChordStructureUnreadable = "chord.structure.unreadable" ["line", "column", "detail"];
    /// The interval name `text` of a chord-name structure is not in the interval catalogue.
    ChordStructureIntervalUnknown = "chord.structure.interval_unknown" ["text"];
    /// The stacked interval `text` of a chord-name structure's symmetric shape (a stack of identical intervals) is not `m3` or `M3`.
    ChordStructureStackedIntervalUnknown = "chord.structure.stacked_interval_unknown" ["text"];
    /// The bass degree `value` of a chord-name structure is outside `min` to `max`.
    ChordStructureBassDegreeOutOfRange = "chord.structure.bass_degree_out_of_range" ["value", "min", "max"];

    /// The fold request is not readable JSON of `{"notes_nGen": [integers], "field": "inner" or "whole"}`.
    ChordFoldRequestUnreadable = "chord.fold_request.unreadable" ["line", "column", "detail"];

    /// The chord record is not readable JSON.
    ChordRecordUnreadable = "chord.record.unreadable" ["line", "column", "detail"];
    /// The chord record is JSON but not an object.
    ChordRecordNotObject = "chord.record.not_object" [];
    /// A normalizer result, not a refusal: the chord record carries `tonic_nGen`, source evidence in another note frame.
    ChordRecordSourceTonicPresent = "chord.record.source_tonic_present" [];
    /// A normalizer result, not a refusal: the chord record's `out_of_scope_reason`, `value`, is not one the rules give.
    ChordRecordOutOfScopeReasonUnknown = "chord.record.out_of_scope_reason_unknown" ["value"];
    /// A normalizer result, not a refusal: the chord record's `mode`, `value`, is not a natural's label followed by `-mode`.
    ChordRecordModeUnknown = "chord.record.mode_unknown" ["value"];
    /// A normalizer result, not a refusal: the chord record lists no notes.
    ChordRecordNotesMissing = "chord.record.notes_missing" [];
    /// A normalizer result, not a refusal: the chord record's `notes_nGen`, `value`, is not a list of integers.
    ChordRecordNotesNotIntegers = "chord.record.notes_not_integers" ["value"];
    /// A normalizer result, not a refusal: the chord record's `bass_nGen`, `value`, is not an integer.
    ChordRecordBassNotInteger = "chord.record.bass_not_integer" ["value"];
    /// A normalizer result, not a refusal: the chord record's `analytical_root_nGen`, `value`, is not an integer.
    ChordRecordAnalyticalRootNotInteger = "chord.record.analytical_root_not_integer" ["value"];
    /// A normalizer result, not a refusal: the chord record's `application_base_nGen`, `value`, is not an integer.
    ChordRecordApplicationBaseNotInteger = "chord.record.application_base_not_integer" ["value"];
    /// A normalizer result, not a refusal: the chord record's `next_application_base_nGen`, `value`, is not an integer.
    ChordRecordNextApplicationBaseNotInteger = "chord.record.next_application_base_not_integer" ["value"];
    /// A normalizer result, not a refusal: the chord record's `next_bass_nGen`, `value`, is not an integer.
    ChordRecordNextBassNotInteger = "chord.record.next_bass_not_integer" ["value"];
    /// A normalizer result, not a refusal: the chord record's `analytical_root_sounded`, `value`, is not true or false.
    ChordRecordSoundedNotBoolean = "chord.record.sounded_not_boolean" ["value"];
    /// A normalizer result, not a refusal: the chord record's `shape_root`, `value`, is not a natural's label.
    ChordRecordShapeRootUnknown = "chord.record.shape_root_unknown" ["value"];
    /// A normalizer result, not a refusal: the chord record's `borrowed_from_mode`, `value`, is not a natural's label followed by `-mode`.
    ChordRecordBorrowedModeUnknown = "chord.record.borrowed_mode_unknown" ["value"];
    /// A normalizer result, not a refusal: the analytical root `root` sounds but is not among the notes `notes`.
    ChordRecordRootNotSounding = "chord.record.root_not_sounding" ["root", "notes"];
    /// A normalizer result, not a refusal: the analytical root is marked silent but is among the notes.
    ChordRecordSilentRootSounds = "chord.record.silent_root_sounds" [];
    /// A normalizer result, not a refusal: the stated application base `base` is not among the notes `notes`.
    ChordRecordBaseNotSounding = "chord.record.base_not_sounding" ["base", "notes"];
    /// A normalizer result, not a refusal: the silent analytical root is the application base and no bass is stated.
    ChordRecordSilentRootNeedsBass = "chord.record.silent_root_needs_bass" [];
    /// A normalizer result, not a refusal: the silent analytical root is the bass.
    ChordRecordSilentRootIsBass = "chord.record.silent_root_is_bass" [];
    /// A normalizer result, not a refusal: the stated shape root or borrowed mode gives no name for the notes `notes`, though another shape root does.
    ChordRecordStatedFunctionYieldsNoName = "chord.record.stated_function_yields_no_name" ["notes"];
    /// A normalizer result, not a refusal: no chord name denotes the notes `notes`.
    ChordRecordNoName = "chord.record.no_name" ["notes"];
    /// The given sounding notes at some time in the evidence interval differ from the notes the evidence observed at that time.
    ChordEvidenceNotesDiffer = "chord.evidence.notes_differ" [];
    /// The lowest given sounding note at some time in the evidence interval differs from the bass the evidence observed at that time.
    ChordEvidenceBassDiffers = "chord.evidence.bass_differs" [];
    /// The harmonic display's interval differs from its analysis interval.
    ChordHarmonicSpanDiffersFromAnalysis = "chord.harmonic_span.differs_from_analysis" [];
    /// The harmonic naming's `key` differs from the analysis's.
    ChordHarmonicNamingDiffersFromAnalysis = "chord.harmonic_naming.differs_from_analysis" ["key"];
    /// Observations marked unavailable list `count` observations.
    ChordUnavailableObservationsNotEmpty = "chord.unavailable_observations.not_empty" ["count"];
    /// Observations marked unavailable were given live notes to bind to.
    ChordUnavailableObservationsLiveGiven = "chord.unavailable_observations.live_given" [];
    /// The harmonic observation status `status` is neither `unavailable` nor `score_observed`.
    ChordObservationStatusUnknown = "chord.observation_status.unknown" ["status"];
    /// A harmonic observation starts after the previous one ends.
    ChordHarmonicObservationsGap = "chord.harmonic_observations.gap" [];
    /// A harmonic observation starts before the previous one ends.
    ChordHarmonicObservationsOverlap = "chord.harmonic_observations.overlap" [];
    /// A harmonic observation ends after the chord's span.
    ChordHarmonicObservationsBeyondSpan = "chord.harmonic_observations.beyond_span" [];
    /// The harmonic observations end before the chord's span ends.
    ChordHarmonicObservationsShortOfSpan = "chord.harmonic_observations.short_of_span" [];
    /// An observation has the status `status` where its notes call for `expected`.
    ChordObservationStatusDiffers = "chord.observation.status_differs" ["status", "expected"];

    /// The song is longer than `max` bytes.
    SongDocumentTooLarge = "song.document.too_large" ["value", "min", "max"];
    /// The song is not readable JSON of a MeloPresto Song.
    SongDocumentUnreadable = "song.document.unreadable" ["line", "column", "detail"];
    /// The song's format version, `value`, is not the one the Kernel reads.
    SongFormatVersionUnsupported = "song.format_version.unsupported" ["value"];
    /// The song's source origin plus its duration has no 64-bit integer value.
    SongSourceWindowOverflow = "song.source_window.overflow" ["source_origin_us", "duration_us"];
    /// The song's source origin, `value` microseconds, is negative.
    SongSourceOriginNegative = "song.source_origin.negative" ["value"];
    /// The song's duration, `value` microseconds, is not greater than zero.
    SongDurationNotPositive = "song.duration.not_positive" ["value"];
    /// The song's source duration, `value` microseconds, is more than `max`.
    SongSourceDurationTooLong = "song.source_duration.too_long" ["value", "max"];
    /// The song's playback window ends at `end_us`, after its source duration `source_duration_us`.
    SongPlaybackWindowBeyondSource = "song.playback_window.beyond_source" ["end_us", "source_duration_us"];
    /// The song's performance history has no states.
    SongStateMapEmpty = "song.state_map.empty" [];
    /// The song's first performance state is not at time zero and score time zero.
    SongStateMapFirstNotAtZero = "song.state_map.first_not_at_zero" [];
    /// The performance time of state `index`, `value` microseconds, is outside `min` to `max`.
    SongStateTimeOutOfRange = "song.state.time_out_of_range" ["index", "value", "min", "max"];
    /// The revision of state `index` is zero.
    SongStateRevisionZero = "song.state.revision_zero" ["index"];
    /// The performance time of state `index` is not later than the previous state's.
    SongStateTimeNotIncreasing = "song.state.time_not_increasing" ["index"];
    /// The score time of state `index` is not later than the previous state's.
    SongStateScoreTimeNotIncreasing = "song.state.score_time_not_increasing" ["index"];
    /// The revision of state `index` is not greater than the previous state's.
    SongStateRevisionNotIncreasing = "song.state.revision_not_increasing" ["index"];
    /// The notation of state `index` has no authored tonic-ambit (tonic-bounded or tonic-centered).
    SongStateTonicAmbitMissing = "song.state.tonic_ambit_missing" ["index"];
    /// A reference or configuration change at score time `at` has no performance state at the same score time.
    SongBoundaryStateMissing = "song.boundary.state_missing" ["at"];
    /// The song's document check in the Kernel's song crate (`melo-song`) refused the song, giving its reason as a sentence in `detail`; coarse until the crate's own task.
    SongDocumentInvalid = "song.document.invalid" ["detail"];
    /// The Kernel's song crate (`melo-song`) refused a note given by period and generator counts, giving its reason as a sentence in `detail`; coarse until the crate's own task.
    SongStructuralNoteInvalid = "song.structural_note.invalid" ["detail"];
    /// The Kernel's song crate (`melo-song`) refused a note given by note-class name and octave, giving its reason as a sentence in `detail`; coarse until the crate's own task.
    SongNamedNoteInvalid = "song.named_note.invalid" ["detail"];
    /// The song state index `value` is outside `min` to `max`.
    SongStateIndexOutOfRange = "song.state_index.out_of_range" ["value", "min", "max"];
    /// The song has no part `part_id` to analyse as the melody.
    SongMelodyPartUnknown = "song.melody_part.unknown" ["part_id"];
    /// The staff request for a song's initial context is not at score time zero.
    SongInitialRequestNotAtStart = "song.initial_request.not_at_start" [];
    /// The staff request for a song's initial context has `count` reference changes.
    SongInitialRequestHasReferenceEvents = "song.initial_request.has_reference_events" ["count"];
    /// The staff request for a song's initial context has `count` tunings.
    SongInitialRequestHasTunings = "song.initial_request.has_tunings" ["count"];
    /// The duration of a song's initial context, `value` microseconds, is outside `min` to `max`.
    SongInitialDurationOutOfRange = "song.initial_duration.out_of_range" ["value", "min", "max"];
    /// The start of an excerpt, `value` microseconds, is outside `min` to `max`.
    SongExcerptStartOutOfRange = "song.excerpt_start.out_of_range" ["value", "min", "max"];
    /// An excerpt ends at `end_us`, not after its start `start_us`.
    SongExcerptEmpty = "song.excerpt.empty" ["start_us", "end_us"];
    /// The end of an excerpt, `value` microseconds, is outside `min` to `max`.
    SongExcerptEndOutOfRange = "song.excerpt_end.out_of_range" ["value", "min", "max"];
    /// The excerpt's source origin, the song's origin plus `start_us`, has no 64-bit integer value.
    SongExcerptOriginOverflow = "song.excerpt.origin_overflow" ["source_origin_us", "start_us"];
    /// A backing offset less the excerpt's start `start_us` has no 64-bit integer value.
    SongExcerptBackingOffsetOverflow = "song.excerpt.backing_offset_overflow" ["offset_us", "start_us"];
    /// The conventional tonic step `text` is not one letter.
    SongTonicStepUnreadable = "song.tonic_step.unreadable" ["text"];
    /// The melody notes are not readable JSON of a list of notes.
    SongMelodyNotesUnreadable = "song.melody_notes.unreadable" ["line", "column", "detail"];
    /// The song schema the Kernel generates has no format version property.
    SongSchemaFormatVersionMissing = "song.schema.format_version_missing" [];
    /// The version-2 song is longer than `max` bytes.
    SongV2ImportTooLarge = "song.v2_import.too_large" ["value", "min", "max"];
    /// The version-2 song is not readable JSON of a version-2 song.
    SongV2ImportUnreadable = "song.v2_import.unreadable" ["line", "column", "detail"];
    /// The version-2 song's format version, `value`, is not 2.
    SongV2ImportFormatVersionUnsupported = "song.v2_import.format_version_unsupported" ["value"];
    /// The version-2 song's key `text` does not start with a letter A to G.
    SongV2ImportTonicStepUnreadable = "song.v2_import.tonic_step_unreadable" ["text"];
    /// The version-2 song's key `text` has more than two accidentals or mixes sharps and flats.
    SongV2ImportTonicAccidentalUnreadable = "song.v2_import.tonic_accidental_unreadable" ["text"];
    /// The version-2 song's mode `mode` is not a mode of the diatonic collection on its key.
    SongV2ImportModeNotDiatonic = "song.v2_import.mode_not_diatonic" ["mode"];
    /// The version-2 song's difficulty level `text` is not one the Kernel knows.
    SongV2ImportDifficultyUnknown = "song.v2_import.difficulty_unknown" ["text"];
    /// A version-2 note's velocity, `value`, is outside `min` to `max`.
    SongV2ImportVelocityOutOfRange = "song.v2_import.velocity_out_of_range" ["value", "min", "max"];
    /// A version-2 time, `value` milliseconds, has no 64-bit integer value in microseconds.
    SongV2ImportTimeOverflow = "song.v2_import.time_overflow" ["value"];
    /// The difficulty level `arrangement` of a version-2 song has two identical notes at the same time.
    SongV2ImportDuplicateNote = "song.v2_import.duplicate_note" ["arrangement"];
    /// The diatonic staff notation the Kernel wrote for a version-2 song is not readable JSON of a staff request.
    SongV2ImportNotationUnreadable = "song.v2_import.notation_unreadable" ["line", "column", "detail"];

    /// The MusicXML staff-state is not readable XML.
    MusicxmlDocumentUnreadable = "musicxml.document.unreadable" ["line", "column", "detail"];
    /// An element is not the MeloPresto element `expected` in the MeloPresto MusicXML namespace.
    MusicxmlElementUnexpected = "musicxml.element.unexpected" ["expected"];
    /// The MeloPresto element `element` has the attribute `attribute`, which it does not take.
    MusicxmlAttributeUnexpected = "musicxml.attribute.unexpected" ["element", "attribute"];
    /// The MeloPresto element `element` lacks the attribute `attribute`.
    MusicxmlAttributeMissing = "musicxml.attribute.missing" ["element", "attribute"];
    /// The attribute `attribute` holds `text`, which is not an integer.
    MusicxmlIntegerUnreadable = "musicxml.integer.unreadable" ["attribute", "text"];
    /// The attribute `attribute` holds `text`, which is not a decimal number.
    MusicxmlDecimalUnreadable = "musicxml.decimal.unreadable" ["attribute", "text"];
    /// The element `element` holds a number, `text`, that cannot be read.
    MusicxmlElementNumberUnreadable = "musicxml.element_number.unreadable" ["element", "text"];
    /// The MeloPresto element `element` holds content it does not take.
    MusicxmlContentUnexpected = "musicxml.content.unexpected" ["element"];
    /// A reference timeline has the element `element` where it needs one initial pitch followed only by relative key changes.
    MusicxmlReferenceTimelineOrderInvalid = "musicxml.reference_timeline.order_invalid" ["element"];
    /// A reference timeline has no initial pitch.
    MusicxmlInitialPitchMissing = "musicxml.initial_pitch.missing" [];
    /// A number read from the reference-timeline XML does not fit the field of the reference timeline it fills (for example a negative denominator, or an alteration beyond the 32-bit range); a value that fits but is refused gets that value's own `staff.*` code.
    MusicxmlReferenceTimelineXmlInvalid = "musicxml.reference_timeline_xml.invalid" ["line", "column", "detail"];
    /// The reference timeline given as JSON is not readable JSON of a reference timeline.
    MusicxmlReferenceTimelineJsonUnreadable = "musicxml.reference_timeline_json.unreadable" ["line", "column", "detail"];
    /// The reference timeline, written back as JSON, lacks `field`.
    MusicxmlReferenceTimelineFieldMissing = "musicxml.reference_timeline.field_missing" ["field"];
    /// The staff number, `value`, is outside `min` to `max`.
    MusicxmlStaffNumberOutOfRange = "musicxml.staff_number.out_of_range" ["value", "min", "max"];
    /// A staff-state has the element `element`, which it does not take.
    MusicxmlStaffChildUnexpected = "musicxml.staff_child.unexpected" ["element"];
    /// A staff-state gives the field `field` twice.
    MusicxmlStaffFieldDuplicate = "musicxml.staff_field.duplicate" ["field"];
    /// The staff configuration given as JSON is not readable JSON of a staff configuration.
    MusicxmlStaffConfigurationJsonUnreadable = "musicxml.staff_configuration_json.unreadable" ["line", "column", "detail"];
    /// The staff configuration's tonic-ambit, written as JSON, is not text.
    MusicxmlTonicAmbitNotText = "musicxml.tonic_ambit.not_text" [];
}

/// A `melo-api` refusal: a code, named data fields and a short message for
/// logs.
///
/// The code ([`ApiErrorCode`]) names one reason a request is refused, as
/// `area.subject.reason` in lower case. Values that differ from case to case
/// (the offending text, number, path, limit, index or name) are fields, never
/// part of the code. Two refusals share a code only when an app would write
/// the same sentence for both. A value out of its range carries `value`, `min`
/// and `max` (and `name` or `path` when one code serves several inputs); text
/// that cannot be read carries `text`; JSON that `serde_json` refuses carries
/// `line`, `column` and `detail` (the parser's own message). The message is a
/// sentence for logs, not something `melo-api` asks an app to show.
///
/// How a `melo-api` file gives codes (the instrument layout functions in
/// `instrument_geometry.rs` are the worked pattern):
///
/// - Declare each code once, in the `api_error_codes!` list in this file,
///   with its field names in order and one sentence saying when it is given.
/// - Build the error with the crate-private `api_error!` macro, which names
///   the code, the message and each field
///   (`api_error!(LayoutPaneOutOfRange, "Invalid ..."; name: "width",
///   value: width, min: 1.0, max: 16384.0)`). It calls [`ApiError::new`],
///   which checks in debug builds that the fields given are exactly the
///   declared ones, in order; a unit test checks every declaration.
/// - A core crate's typed error becomes an `ApiError` through one
///   `impl From<CoreError> for ApiError` with an exhaustive `match`, no
///   wildcard arm, so that the compiler refuses a core error without a code.
///   The message is the core error's `Display` sentence (as for
///   `melo_wicki::WhobawiPaneError`).
/// - A refusal written in `melo-api` keeps the sentence it had as its
///   message. A check that names several causes at once becomes one code per
///   cause.
/// - JSON a caller gives that `serde_json` refuses becomes one code per kind
///   of document, built with `json_unreadable`; a reply that cannot be
///   written becomes `json.reply.unwritable` through `json_reply_unwritable`.
/// - Each refusal is printed by the output corpus tool as
///   `refused <code> <fields> | <message>`; a test that checks a refusal
///   checks its code, and a field where the old text carried a value.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    code: ApiErrorCode,
    fields: Vec<(&'static str, Value)>,
    message: String,
}

impl ApiError {
    /// Builds a refusal. `fields` are the code's declared fields, each once,
    /// in the declared order; a debug build panics otherwise.
    pub fn new(
        code: ApiErrorCode,
        fields: impl IntoIterator<Item = (&'static str, Value)>,
        message: impl Into<String>,
    ) -> Self {
        let fields: Vec<(&'static str, Value)> = fields.into_iter().collect();
        debug_assert!(
            fields.iter().map(|(name, _)| *name).eq(code.field_names().iter().copied()),
            "fields of {} must be {:?}",
            code.text(),
            code.field_names()
        );
        Self { code, fields, message: message.into() }
    }

    pub fn code(&self) -> ApiErrorCode {
        self.code
    }

    /// The code text, for example `layout.pane.out_of_range`.
    pub fn code_text(&self) -> &'static str {
        self.code.text()
    }

    /// The fields, in the code's declared order.
    pub fn fields(&self) -> &[(&'static str, Value)] {
        &self.fields
    }

    /// The value of one field.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find(|(field, _)| *field == name).map(|(_, value)| value)
    }

    /// The short message for logs.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The fields as one compact JSON object, in the declared order.
    pub fn fields_json(&self) -> String {
        let mut text = String::from("{");
        for (index, (name, value)) in self.fields.iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            text.push_str(&Value::from(*name).to_string());
            text.push(':');
            text.push_str(&value.to_string());
        }
        text.push('}');
        text
    }

    /// `{"code":"…","fields":{…},"message":"…"}`.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"code\":{},\"fields\":{},\"message\":{}}}",
            Value::from(self.code.text()),
            self.fields_json(),
            Value::from(self.message.as_str())
        )
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

/// The message. Offered for callers outside the Kernel and the bindings
/// whose own functions return `Result<_, String>`.
impl From<ApiError> for String {
    fn from(error: ApiError) -> Self {
        error.message
    }
}

/// Builds an [`ApiError`]: `api_error!(Code, message; field: value, ...)`.
macro_rules! api_error {
    ($code:ident, $message:expr $(; $($field:ident : $value:expr),* $(,)?)?) => {
        $crate::error::ApiError::new(
            $crate::error::ApiErrorCode::$code,
            [$($((stringify!($field), ::serde_json::json!($value)),)*)?],
            $message,
        )
    };
}
pub(crate) use api_error;

/// JSON a caller gave that `serde_json` refused, as `code` (a code declared
/// with the fields `line`, `column` and `detail`), with `message` for logs.
pub(crate) fn json_unreadable(
    code: ApiErrorCode,
    error: &serde_json::Error,
    message: impl Into<String>,
) -> ApiError {
    let whole = error.to_string();
    let suffix = format!(" at line {} column {}", error.line(), error.column());
    let detail = whole.strip_suffix(&suffix).unwrap_or(&whole).to_string();
    ApiError::new(
        code,
        [
            ("line", Value::from(error.line())),
            ("column", Value::from(error.column())),
            ("detail", Value::from(detail)),
        ],
        message,
    )
}

/// A reply the Kernel could not write as JSON.
pub(crate) fn json_reply_unwritable(error: serde_json::Error) -> ApiError {
    let message = error.to_string();
    api_error!(JsonReplyUnwritable, message.clone(); detail: message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_declared_once_in_area_subject_reason_form_with_a_sentence() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ApiErrorCode::all() {
            assert!(seen.insert(code.text()), "{} declared twice", code.text());
            assert!(code.description().ends_with('.'), "{}", code.text());
            let parts: Vec<&str> = code.text().split('.').collect();
            assert_eq!(parts.len(), 3, "{}", code.text());
            for part in parts {
                assert!(
                    !part.is_empty()
                        && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                        && !part.starts_with('_')
                        && !part.ends_with('_'),
                    "{}",
                    code.text()
                );
            }
            let names = code.field_names();
            let distinct: std::collections::BTreeSet<_> = names.iter().collect();
            assert_eq!(distinct.len(), names.len(), "{}", code.text());
            for name in names {
                assert!(name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
            }
        }
    }

    #[test]
    fn every_declared_code_builds_with_exactly_its_declared_fields() {
        for code in ApiErrorCode::all() {
            let fields: Vec<(&'static str, Value)> =
                code.field_names().iter().map(|name| (*name, Value::from(1))).collect();
            let error = ApiError::new(*code, fields, "message");
            assert_eq!(error.fields().len(), code.field_names().len());
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "fields of layout.pane.out_of_range")]
    fn a_field_missing_from_a_refusal_is_caught() {
        let _ = api_error!(LayoutPaneOutOfRange, "Invalid"; name: "width", value: 0.0, min: 1.0);
    }

    #[test]
    fn a_refusal_prints_as_json_in_declared_field_order() {
        let error = api_error!(LayoutPaneOutOfRange, "Invalid \"x\"";
            name: "width", value: 0.5, min: 1.0, max: 16384.0);
        assert_eq!(error.code_text(), "layout.pane.out_of_range");
        assert_eq!(error.to_string(), "Invalid \"x\"");
        assert_eq!(String::from(error.clone()), "Invalid \"x\"");
        assert_eq!(error.field("value"), Some(&Value::from(0.5)));
        assert_eq!(
            error.to_json(),
            r#"{"code":"layout.pane.out_of_range","fields":{"name":"width","value":0.5,"min":1.0,"max":16384.0},"message":"Invalid \"x\""}"#
        );
    }

    #[test]
    fn refused_json_keeps_the_parser_message_and_its_position() {
        let parse = serde_json::from_str::<Value>("{\n  bogus").unwrap_err();
        let error = json_unreadable(ApiErrorCode::LayoutPaneLayoutUnreadable, &parse, parse.to_string());
        assert_eq!(error.message(), parse.to_string());
        assert_eq!(error.field("line"), Some(&Value::from(2)));
        assert_eq!(error.field("column"), Some(&Value::from(3)));
        assert_eq!(error.field("detail"), Some(&Value::from("key must be a string")));
    }
}
