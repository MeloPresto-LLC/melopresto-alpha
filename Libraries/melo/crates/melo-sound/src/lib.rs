//! `melo-sound` — load MeloPresto Sound instrument files + body/temperament libraries, place
//! modes (cents → Hz) the Dynamic Tonality way, and drive [`dt_synth`] polyphonically.
//!
//! **Boundary discipline** (Libraries.md §1.3): this crate owns serde, JSON, cents, and the
//! spectral-match/prime-limit math; it hands `dt_synth` only `ResonatorMode`s in Hz and
//! DSP `VoiceParams`.
//!
//! The [`ModalEngine`] is a faithful Rust implementation of the 2032 voice graph:
//! per-note string banks, a GLOBAL body bank and a
//! STEREO `freeverb~`, vibrato, and dry/wet scaled by each preset's Volume — exactly 2032's
//! main patch (`poly~ -> *~0.5 -> p Body -> "Reverb and Level"`).

use dt_sound::{GlobalRender, ModalCore, VoiceStart};
#[cfg(test)]
use dt_synth::MAX_STR;
use dt_synth::{ResonatorMode, VoiceParams, MAX_MODES, MAX_VOICES};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

use dt_tuning::blue_axis::{
    BlueAxisAlignment, BlueAxisMapError, BlueAxisClassMap, BlueAxisEvaluator, BlueAxisTarget,
};
use dt_tuning::{
    arousal_master_gain_multiplier, dtf0_frequency, dtf0_jk_pair_2032, dtf0_note_for_jk_2032,
    effective_pluck_position_percent,
    ArousalPlacement, DtTuning, DtTuningError, Dtf0JiMap, Dtf0JiMapError, Dtf0NoteOutsideTable,
    Dtf0Output, StringModeInputs, StringModeScratch,
    PLUCK_POSITION_MAX_PERCENT,
    PLUCK_POSITION_MIN_PERCENT,
};

pub type Result<T> = std::result::Result<T, MeloSoundError>;

/// Why `melo-sound` refused a request. Each variant carries the values that
/// differ from case to case; `Display` writes the sentence for logs.
#[derive(Debug)]
pub enum MeloSoundError {
    /// The MeloPresto Sound text is not readable JSON of a MeloPresto Sound.
    SoundUnreadable(serde_json::Error),
    /// The body text is not readable JSON of a body.
    BodyUnreadable(serde_json::Error),
    /// The temperament text is not readable JSON of a temperament.
    TemperamentUnreadable(serde_json::Error),
    /// The sound-library text is not readable JSON.
    LibraryTextUnreadable(serde_json::Error),
    /// A list or a member of the sound-library text is missing or is not what
    /// the text holds there: `name` is `temperaments`, `bodies` or `sounds`
    /// for a list, or `file_name` or `text` for a member of a sound.
    LibraryTextMemberInvalid { name: &'static str },
    /// The MeloPresto Sound could not be written as JSON.
    SoundUnwritable(serde_json::Error),
    /// The temperament does not state `prime_map_11limit` as two rows of at
    /// least three whole numbers.
    TemperamentPrimeMapShape { temperament: String },
    /// The temperament's prime map gives no just-intonation pitches.
    TemperamentJiMap { temperament: String, error: Dtf0JiMapError },
    /// The temperament text states no `comma_5limit`.
    TemperamentCommaMissing,
    /// The temperament text's `comma_5limit` holds `length` numbers, not three.
    TemperamentCommaShape { length: usize },
    /// No temperament of the sound library has the exact definition asked for
    /// (see [`ModalEngine::temperament_with_exact_definition`]).
    NoTemperamentWithExactDefinition,
    /// A lattice coordinate (`name` is `n_per` or `n_gen`) is outside the
    /// range the 2032 lattice holds.
    LatticeOutOfRange { name: &'static str, value: i32, min: i32, max: i32 },
    /// The tuning numbers make no tuning.
    Tuning(DtTuningError),
    /// The 2032 note index is outside the note table.
    NoteOutsideTable(Dtf0NoteOutsideTable),
    /// The Blue Axis dataset is not a valid dataset.
    BlueAxisMap(BlueAxisMapError),
    /// A live parameter's value is not finite.
    NotFinite { path: &'static str },
    /// A live parameter's value is outside its range `min..=max`; the setter
    /// changed nothing.
    LiveParameterOutOfRange { path: &'static str, value: f32, min: f32, max: f32 },
    /// A prime-limit code is not one of the stated codes `min..=max`.
    PrimeLimitOutOfRange { path: &'static str, value: f32, min: f32, max: f32 },
    /// The exciter mode text names no exciter mode.
    UnknownExciterMode { text: String },
    /// No MeloPresto Sound instrument is loaded.
    NoInstrument,
    /// No temperament is loaded.
    NoTemperament,
    /// The sample rate is not finite or is outside `min..=max` Hz.
    SampleRateOutOfRange { value: f32, min: f32, max: f32 },
    /// The master gain is not finite or is below zero.
    MasterGainInvalid { value: f32 },
    /// No loaded MeloPresto Sound has this name.
    UnknownInstrument { name: String },
    /// The live MeloPresto Sound breaks the MeloPresto Sound rules.
    SoundInvalid(Vec<MeloSoundDiagnostic>),
    /// The temperament named at `path` is not in the loaded library. `path`
    /// is `tuning.temperament` for the one sound handed in, and
    /// `sounds[i].tuning.temperament` for the sound at position `i` of the
    /// list a library is built from.
    UnknownTemperament { path: String, name: String, live_sound: bool },
    /// The body named at `path` is not in the loaded library. `path` is
    /// `body.model` or `sounds[i].body.model`, as for `UnknownTemperament`.
    UnknownBody { path: String, name: String, live_sound: bool },
    /// A prepared tuning number (`name` is `generator`, `period` or
    /// `reference`) is not finite or is outside `min..=max`.
    PreparedOutOfRange { name: &'static str, value: f32, min: f32, max: f32 },
    /// The Arousal component parameter is not one the instrument has.
    UnknownArousalComponent { id: String },
    /// The MeloPresto Sound states the number at `path` as a list (2032's
    /// `[value, ramp]` form); a MeloPresto Sound states every number as a
    /// number.
    NumberWrittenAsList { path: String },
    /// The Tone Diamond point `(x, y)` has both coordinates in range but lies
    /// outside the diamond: at height `y` the diamond spans `min..=max` in
    /// `x`. The setter changed nothing.
    ToneDiamondOutsideDiamond { x: f32, y: f32, min: f32, max: f32 },
    /// `id` names no number parameter of the sound-production component (or
    /// names one that cannot be read back).
    UnknownParameter { id: String },
}

impl std::fmt::Display for MeloSoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SoundUnreadable(error)
            | Self::BodyUnreadable(error)
            | Self::TemperamentUnreadable(error)
            | Self::LibraryTextUnreadable(error)
            | Self::SoundUnwritable(error) => write!(f, "{error}"),
            Self::TemperamentPrimeMapShape { temperament } => write!(
                f,
                "temperament {temperament} must state prime_map_11limit as two rows of at least three whole numbers"
            ),
            Self::TemperamentJiMap { temperament, error } => {
                write!(f, "temperament {temperament}: {error}")
            }
            Self::LibraryTextMemberInvalid { name: name @ ("file_name" | "text") } => {
                write!(f, "library text: every sound needs a string \"{name}\"")
            }
            Self::LibraryTextMemberInvalid { name: "sounds" } => {
                f.write_str("library text: \"sounds\" must be a list")
            }
            Self::LibraryTextMemberInvalid { name } => {
                write!(f, "library text: \"{name}\" must be a list of strings")
            }
            Self::TemperamentCommaMissing => f.write_str("Temperament has no exact comma"),
            Self::TemperamentCommaShape { .. } => f.write_str("Invalid five-limit comma"),
            Self::NoTemperamentWithExactDefinition => f.write_str(
                "no temperament of the sound library has the snapshot's exact definition",
            ),
            Self::LatticeOutOfRange { .. } => f.write_str("note is outside the lattice range"),
            Self::Tuning(error) => write!(f, "{error}"),
            Self::NoteOutsideTable(error) => write!(f, "{error}"),
            Self::BlueAxisMap(error) => write!(f, "{error}"),
            Self::NotFinite { path } => write!(f, "{path} must be finite"),
            Self::LiveParameterOutOfRange { path, value, min, max } => {
                write!(f, "{path} {value} is outside its range {min}..={max}")
            }
            Self::PrimeLimitOutOfRange { .. } => {
                write!(f, "tuning.prime_limit must be {}", prime_limit_codes_text())
            }
            Self::UnknownExciterMode { text } => write!(f, "unknown exciter.mode: {text}"),
            Self::NoInstrument => f.write_str("no current MeloPresto Sound instrument is loaded"),
            Self::NoTemperament => {
                f.write_str("no temperament is loaded, so there are no just-intonation pitches")
            }
            Self::SampleRateOutOfRange { value, min, max } => {
                write!(f, "sample rate {value} outside the supported {min}..={max} Hz range")
            }
            Self::MasterGainInvalid { value } => {
                write!(f, "master gain {value} must be finite and non-negative")
            }
            Self::UnknownInstrument { name } => write!(f, "unknown instrument: {name}"),
            Self::SoundInvalid(diagnostics) => {
                // Each fault as `path: sentence`, separated by `; `.
                for (index, diagnostic) in diagnostics.iter().enumerate() {
                    write!(
                        f,
                        "{}{}: {}",
                        if index > 0 { "; " } else { "" },
                        diagnostic.path,
                        diagnostic.message
                    )?;
                }
                Ok(())
            }
            Self::UnknownTemperament { path, name, live_sound: true } => {
                write!(f, "unknown {path} for live MeloPresto Sound: {name}")
            }
            Self::UnknownTemperament { path, name, live_sound: false }
            | Self::UnknownBody { path, name, live_sound: false } => write!(f, "unknown {path}: {name}"),
            Self::UnknownBody { path, name, live_sound: true } => {
                write!(f, "unknown {path} for live MeloPresto Sound: {name}")
            }
            Self::PreparedOutOfRange { name, .. } => {
                write!(f, "prepared {name} is outside its finite range")
            }
            Self::UnknownArousalComponent { id } => {
                write!(f, "unknown Arousal component parameter: {id}")
            }
            Self::NumberWrittenAsList { path } => {
                write!(f, "{path} must be a number, not a list")
            }
            Self::UnknownParameter { id } => {
                write!(f, "unknown or non-f32 live MeloPresto Sound parameter: {id}")
            }
            Self::ToneDiamondOutsideDiamond { x, y, min, max } => write!(
                f,
                "Tone Diamond point ({x}, {y}) is outside the diamond: at y {y}, x must be within {min}..={max}"
            ),
        }
    }
}

impl std::error::Error for MeloSoundError {}

impl From<DtTuningError> for MeloSoundError {
    fn from(error: DtTuningError) -> Self {
        Self::Tuning(error)
    }
}

impl From<Dtf0NoteOutsideTable> for MeloSoundError {
    fn from(error: Dtf0NoteOutsideTable) -> Self {
        Self::NoteOutsideTable(error)
    }
}

impl From<BlueAxisMapError> for MeloSoundError {
    fn from(error: BlueAxisMapError) -> Self {
        Self::BlueAxisMap(error)
    }
}

// --- temperament -----------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Range3 {
    pub min: f32,
    pub default: f32,
    pub max: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Generator {
    pub cents: Range3,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Partials {
    pub n_period: Vec<Option<i32>>,
    pub n_generator: Vec<Option<i32>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Temperament {
    pub name: String,
    pub period_cents: Range3,
    pub generator: Generator,
    /// How the temperament maps the primes 2, 3, 5, 7 and 11: the first row
    /// gives each prime's whole number of periods and the second its whole
    /// number of generators. The Kernel computes the temperament's
    /// just-intonation pitches from the first three columns.
    pub prime_map_11limit: Vec<Vec<i32>>,
    /// The comma the temperament tempers out, as the exponents of the primes
    /// 2, 3 and 5.
    pub comma_5limit: [i32; 3],
    pub partials: Partials,
}

impl Temperament {
    /// The temperament's just-intonation pitches, computed from its prime map
    /// (`KERN-014`: no table is compiled into the Kernel).
    pub fn ji_map(&self) -> Result<Dtf0JiMap> {
        let row = |index: usize| -> Result<[i32; 3]> {
            self.prime_map_11limit
                .get(index)
                .and_then(|row| row.get(..3))
                .and_then(|row| <[i32; 3]>::try_from(row).ok())
                .ok_or_else(|| MeloSoundError::TemperamentPrimeMapShape {
                    temperament: self.name.clone(),
                })
        };
        if self.prime_map_11limit.len() != 2 {
            return Err(MeloSoundError::TemperamentPrimeMapShape { temperament: self.name.clone() });
        }
        Dtf0JiMap::from_prime_map(row(0)?, row(1)?).map_err(|error| MeloSoundError::TemperamentJiMap {
            temperament: self.name.clone(),
            error,
        })
    }

    /// Whether the temperament has the exact definition of a tuning snapshot:
    /// its prime map, written as the snapshot writes its canonical mapping
    /// (`[[a,b,c,d,e];[f,g,h,i,j]]`), is `canonical_mapping`, and
    /// `comma_monzos` contains its comma (as the exponents of the primes 2, 3,
    /// 5, 7 and 11). A prime map that is not two rows of five numbers matches
    /// no snapshot.
    fn has_exact_definition(&self, canonical_mapping: &str, comma_monzos: &[[i32; 5]]) -> bool {
        if self.prime_map_11limit.len() != 2 || self.prime_map_11limit.iter().any(|row| row.len() != 5) {
            return false;
        }
        let rows = self
            .prime_map_11limit
            .iter()
            .map(|row| {
                format!("[{}]", row.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
            })
            .collect::<Vec<_>>();
        let [two, three, five] = self.comma_5limit;
        format!("[{}]", rows.join(";")) == canonical_mapping
            && comma_monzos.contains(&[two, three, five, 0, 0])
    }
}

// --- body ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Body {
    pub name: String,
    /// Each mode is `[frequency_hz, gain, decay_rate_hz]` (CNMAT resonators~ model).
    pub modes: Vec<[f32; 3]>,
}

// --- melosound (instrument) -------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<Rights>,
    #[serde(default, flatten)]
    pub extra: HashMap<String, Value>,
}

/// Rights metadata for a MeloPresto Sound file.
///
/// The serialized field names intentionally match the SPDX/REUSE tags. The
/// license value should be an SPDX license identifier or expression, such as
/// Examples include CC-BY-4.0, Apache-2.0, and project-specific identifiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rights {
    #[serde(rename = "SPDX-FileCopyrightText")]
    pub spdx_file_copyright_text: String,
    #[serde(rename = "SPDX-License-Identifier")]
    pub spdx_license_identifier: String,
}

impl Rights {
    pub fn new(copyright_text: impl Into<String>, license_expression: impl Into<String>) -> Self {
        Self {
            spdx_file_copyright_text: copyright_text.into(),
            spdx_license_identifier: license_expression.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tuning {
    pub temperament: String,
    pub generator_cents: f32,
    pub period_cents: f32,
    pub prime_limit: i32, // 0/1/2 -> 5/7/11-limit
    pub reference_tone: f32,
    pub tone_diamond: ToneDiamond,
}

/// 2032's Tone Diamond data model.
///
/// The factory preset fields named `ToneDiamond::ToneDiamondX/Y` are represented in MeloPresto Sound
/// JSON as `tuning.tone_diamond.x/y`. The stored X/Y point is converted through diamond geometry
/// before it reaches synthesis: X alone is not the spectral-match amount when Y is nonzero.
///
/// This type deliberately represents the data structure behind the UI, not the widget itself.
/// UI code can move the visible crosshair freely within the diamond; synthesis code consumes the
/// derived [`ToneDiamondControls`] so the geometry-specific interpretation stays in one place.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToneDiamond {
    pub x: f32,
    pub y: f32,
}

impl ToneDiamond {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The right vertex in the canonical 2032 Tone Diamond.
    pub const fn max_consonance() -> Self {
        Self { x: 100.0, y: 0.0 }
    }

    /// The Major Just Intonation vertex in the canonical 2032 Tone Diamond.
    pub const fn major_ji() -> Self {
        Self { x: 50.0, y: 100.0 }
    }

    /// Clamp to the Tone Diamond's visible bounds.
    ///
    /// The visible diamond has endpoints at left `(0, 0)`, right `(100, 0)`, and top/bottom
    /// `(50, +/-100)`. X is clipped by the current Y before deriving `lambda`.
    pub fn clamped(self) -> Self {
        let y = self.y.clamp(TONE_DIAMOND_Y.min, TONE_DIAMOND_Y.max);
        let (x_min, x_max) = tone_diamond_x_range(y);
        let x = self.x.clamp(x_min, x_max);
        Self { x, y }
    }

    /// Convert the stored X/Y point to the controls routed to `DTSpectrum` and `DTf0`.
    pub fn controls(self) -> dt_tuning::ToneDiamondControls {
        let p = self.clamped();
        dt_tuning::ToneDiamondControls::from_point(p.x, p.y)
    }
}

/// The diamond's width at height `y`: the `x` range of its points there. The
/// diamond's vertices are left `(0, 0)`, right `(100, 0)` and top and bottom
/// `(50, +/-100)`.
fn tone_diamond_x_range(y: f32) -> (f32, f32) {
    let half_y = y.abs() * 0.5;
    (TONE_DIAMOND_X.min + half_y, TONE_DIAMOND_X.max - half_y)
}

/// A Tone Diamond point, refused unless each coordinate is inside its range
/// and the point is inside the diamond. The refusal asks for no memory.
fn tone_diamond_point(x: f32, y: f32) -> Result<ToneDiamond> {
    let y = live_param_in(y, &TONE_DIAMOND_Y)?;
    let x = live_param_in(x, &TONE_DIAMOND_X)?;
    let (min, max) = tone_diamond_x_range(y);
    if x < min || x > max {
        return Err(MeloSoundError::ToneDiamondOutsideDiamond { x, y, min, max });
    }
    Ok(ToneDiamond::new(x, y))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pluck {
    #[serde(deserialize_with = "de_scalar")]
    pub position: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub size: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Impact {
    #[serde(deserialize_with = "de_scalar")]
    pub hardness: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Continuous {
    #[serde(deserialize_with = "de_scalar")]
    pub fade: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub pitch: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub q: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adsr4 {
    #[serde(deserialize_with = "de_scalar")]
    pub attack: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub decay: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub sustain: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub release: f32,
}
impl Adsr4 {
    fn array(&self) -> [f32; 4] {
        [self.attack, self.decay, self.sustain, self.release]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exciter {
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(deserialize_with = "de_scalar")]
    pub type_id: f32,
    pub pluck: Pluck,
    pub impact: Impact,
    pub continuous: Continuous,
    pub bow: Adsr4,
    pub noise: Adsr4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResonatorParams {
    #[serde(deserialize_with = "de_scalar")]
    pub material: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub brightness: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub decay: f32,
    #[serde(deserialize_with = "de_scalar")]
    pub note_off_decay: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyRef {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_index: Option<i32>,
    #[serde(deserialize_with = "de_scalar")]
    pub xfade: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reverb {
    pub mix: f32,
    pub damping: f32,
    pub room_size: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vibrato {
    pub amount: f32,
    pub attack: f32,
    pub speed: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fx {
    pub reverb: Reverb,
    pub vibrato: Vibrato,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalParams {
    pub volume: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeloSound {
    #[serde(rename = "melosound_version")]
    pub melo_sound_version: String,
    pub meta: Meta,
    pub tuning: Tuning,
    pub body: BodyRef,
    pub exciter: Exciter,
    pub resonator: ResonatorParams,
    pub fx: Fx,
    pub global: GlobalParams,
    pub expression: Expression,
}

// --- expression controls -----------------------------------------------------

// The four expression controls are defined once, in `melo-defaults`
// (`KERN-010`); the sound-production component reads those definitions.
use melo_defaults::expression_controls::{
    AROUSAL_CONTROL, DYNAMICS_CONTROL, TREMOLO_INTENSITY_CONTROL, VIBRATO_INTENSITY_CONTROL,
};

// --- sample rate -------------------------------------------------------------

/// The lowest sample rate, in Hz, the sound-production component renders at.
/// It protects the component from an absurd request (a rate near zero divides
/// the vibrato and envelope arithmetic).
pub const SAMPLE_RATE_MIN_HZ: f32 = 8_000.0;
/// The highest sample rate, in Hz, the sound-production component renders at.
pub const SAMPLE_RATE_MAX_HZ: f32 = 192_000.0;

// --- live parameters ---------------------------------------------------------

/// The facts of one live parameter of [`ModalEngine`]: its identifier, the
/// range outside which every setter refuses a value and against which every
/// MeloPresto Sound is validated, and - only where no MeloPresto Sound sets the parameter - the value
/// it has until something sets it. A parameter a sound sets has no default:
/// the loaded sound states its value. The four expression controls keep their
/// own definition (`melo_defaults::expression_controls`, `KERN-010`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveParameter {
    pub id: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: Option<f32>,
}

impl LiveParameter {
    /// The value an engine starts with for a parameter that has a default.
    const fn start_value(&self) -> f32 {
        match self.default {
            Some(value) => value,
            None => panic!("this live parameter has no default"),
        }
    }
}

pub const RESONATOR_BRIGHTNESS: LiveParameter = LiveParameter {
    id: "resonator.brightness",
    min: 0.0,
    max: 200.0,
    default: None,
};

pub const RESONATOR_MATERIAL: LiveParameter = LiveParameter {
    id: "resonator.material",
    min: 0.0,
    max: 200.0,
    default: None,
};

pub const RESONATOR_DECAY: LiveParameter = LiveParameter {
    id: "resonator.decay",
    min: 1.0,
    max: 200.0,
    default: None,
};

pub const RESONATOR_NOTE_OFF_DECAY: LiveParameter = LiveParameter {
    id: "resonator.note_off_decay",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const EXCITER_PLUCK_POSITION: LiveParameter = LiveParameter {
    id: "exciter.pluck_position",
    min: PLUCK_POSITION_MIN_PERCENT,
    max: PLUCK_POSITION_MAX_PERCENT,
    default: None,
};

pub const EXCITER_PLUCK_SIZE: LiveParameter = LiveParameter {
    id: "exciter.pluck_size",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const BODY_XFADE: LiveParameter = LiveParameter {
    id: "body.xfade",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const REVERB_MIX: LiveParameter = LiveParameter {
    id: "fx.reverb.mix",
    min: 0.0,
    max: 1.0,
    default: None,
};

pub const REVERB_ROOM_SIZE: LiveParameter = LiveParameter {
    id: "fx.reverb.room_size",
    min: 0.0,
    max: 1.0,
    default: None,
};

pub const REVERB_DAMPING: LiveParameter = LiveParameter {
    id: "fx.reverb.damping",
    min: 0.0,
    max: 1.0,
    default: None,
};

pub const GLOBAL_VOLUME: LiveParameter = LiveParameter {
    id: "global.volume",
    min: 0.0,
    max: 1.0,
    default: None,
};

pub const VIBRATO_AMOUNT: LiveParameter = LiveParameter {
    id: "vibrato.amount",
    min: 0.0,
    max: 0.03,
    default: None,
};

pub const VIBRATO_ATTACK: LiveParameter = LiveParameter {
    id: "vibrato.attack",
    min: 0.0,
    max: 5000.0,
    default: None,
};

pub const VIBRATO_SPEED: LiveParameter = LiveParameter {
    id: "vibrato.speed",
    min: 0.5,
    max: 14.0,
    default: None,
};

pub const TUNING_GENERATOR_CENTS: LiveParameter = LiveParameter {
    id: "tuning.generator_cents",
    min: 0.0,
    max: 2000.0,
    default: None,
};

pub const TUNING_PERIOD_CENTS: LiveParameter = LiveParameter {
    id: "tuning.period_cents",
    min: 1.0,
    max: 2400.0,
    default: None,
};

pub const TUNING_REFERENCE_TONE: LiveParameter = LiveParameter {
    id: "tuning.reference_tone",
    min: 20.0,
    max: 4000.0,
    default: None,
};

pub const TUNING_PRIME_LIMIT: LiveParameter = LiveParameter {
    id: "tuning.prime_limit",
    min: 0.0,
    max: 2.0,
    default: None,
};

pub const TONE_DIAMOND_X: LiveParameter = LiveParameter {
    id: "tuning.tone_diamond.x",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const TONE_DIAMOND_Y: LiveParameter = LiveParameter {
    id: "tuning.tone_diamond.y",
    min: -100.0,
    max: 100.0,
    default: None,
};

pub const EXCITER_MODE: LiveParameter = LiveParameter {
    id: "exciter.mode",
    min: 0.0,
    max: 2.0,
    default: None,
};

pub const EXCITER_IMPACT_HARDNESS: LiveParameter = LiveParameter {
    id: "exciter.impact_hardness",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const EXCITER_CONTINUOUS_FADE: LiveParameter = LiveParameter {
    id: "exciter.continuous_fade",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const EXCITER_CONTINUOUS_PITCH: LiveParameter = LiveParameter {
    id: "exciter.continuous_pitch",
    min: 0.0,
    max: 100.0,
    default: None,
};

pub const EXCITER_CONTINUOUS_Q: LiveParameter = LiveParameter {
    id: "exciter.continuous_q",
    min: 1.0,
    max: 25.0,
    default: None,
};

pub const EXCITER_MIC_GAIN: LiveParameter = LiveParameter {
    id: "exciter.mic_gain",
    min: 0.0,
    max: 4.0,
    default: Some(1.0),
};

pub const EXCITER_BOW_ATTACK_MS: LiveParameter = LiveParameter {
    id: "exciter.bow.attack_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const EXCITER_BOW_DECAY_MS: LiveParameter = LiveParameter {
    id: "exciter.bow.decay_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const EXCITER_BOW_SUSTAIN: LiveParameter = LiveParameter {
    id: "exciter.bow.sustain",
    min: 0.0,
    max: 200.0,
    default: None,
};

pub const EXCITER_BOW_RELEASE_MS: LiveParameter = LiveParameter {
    id: "exciter.bow.release_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const EXCITER_NOISE_ATTACK_MS: LiveParameter = LiveParameter {
    id: "exciter.noise.attack_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const EXCITER_NOISE_DECAY_MS: LiveParameter = LiveParameter {
    id: "exciter.noise.decay_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const EXCITER_NOISE_SUSTAIN: LiveParameter = LiveParameter {
    id: "exciter.noise.sustain",
    min: 0.0,
    max: 200.0,
    default: None,
};

pub const EXCITER_NOISE_RELEASE_MS: LiveParameter = LiveParameter {
    id: "exciter.noise.release_ms",
    min: 0.0,
    max: 500.0,
    default: None,
};

pub const BLUE_AXIS: LiveParameter = LiveParameter {
    id: "blue.axis",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_RICHNESS: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.richness",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_DOPPELGANGER: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.doppelganger",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_BRIGHTNESS_OFFSET: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.brightness_offset",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_RESONATOR_BRIGHTNESS: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.resonator_brightness",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_RESONATOR_DECAY: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.resonator_decay",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_MASTER_GAIN: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.master_gain",
    min: -1.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_RETAINED_ENERGY: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.retained_energy",
    min: -1.0,
    max: 1.0,
    default: None,
};

pub const AROUSAL_HOST_SHIMMER_ACTIVITY: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.host_shimmer_activity",
    min: 0.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_DOP_SHIMMER_ACTIVITY: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.dop_shimmer_activity",
    min: 0.0,
    max: 1.0,
    default: Some(0.0),
};

pub const AROUSAL_DOP_JITTER_ACTIVITY: LiveParameter = LiveParameter {
    id: "expression_axis.arousal.dop_jitter_activity",
    min: 0.0,
    max: 1.0,
    default: Some(0.0),
};

/// Every live parameter above, in one list.
pub const LIVE_PARAMETERS: &[LiveParameter] = &[
    RESONATOR_BRIGHTNESS,
    RESONATOR_MATERIAL,
    RESONATOR_DECAY,
    RESONATOR_NOTE_OFF_DECAY,
    EXCITER_PLUCK_POSITION,
    EXCITER_PLUCK_SIZE,
    BODY_XFADE,
    REVERB_MIX,
    REVERB_ROOM_SIZE,
    REVERB_DAMPING,
    GLOBAL_VOLUME,
    VIBRATO_AMOUNT,
    VIBRATO_ATTACK,
    VIBRATO_SPEED,
    TUNING_GENERATOR_CENTS,
    TUNING_PERIOD_CENTS,
    TUNING_REFERENCE_TONE,
    TUNING_PRIME_LIMIT,
    TONE_DIAMOND_X,
    TONE_DIAMOND_Y,
    EXCITER_MODE,
    EXCITER_IMPACT_HARDNESS,
    EXCITER_CONTINUOUS_FADE,
    EXCITER_CONTINUOUS_PITCH,
    EXCITER_CONTINUOUS_Q,
    EXCITER_MIC_GAIN,
    EXCITER_BOW_ATTACK_MS,
    EXCITER_BOW_DECAY_MS,
    EXCITER_BOW_SUSTAIN,
    EXCITER_BOW_RELEASE_MS,
    EXCITER_NOISE_ATTACK_MS,
    EXCITER_NOISE_DECAY_MS,
    EXCITER_NOISE_SUSTAIN,
    EXCITER_NOISE_RELEASE_MS,
    BLUE_AXIS,
    AROUSAL_RICHNESS,
    AROUSAL_DOPPELGANGER,
    AROUSAL_BRIGHTNESS_OFFSET,
    AROUSAL_RESONATOR_BRIGHTNESS,
    AROUSAL_RESONATOR_DECAY,
    AROUSAL_MASTER_GAIN,
    AROUSAL_RETAINED_ENERGY,
    AROUSAL_HOST_SHIMMER_ACTIVITY,
    AROUSAL_DOP_SHIMMER_ACTIVITY,
    AROUSAL_DOP_JITTER_ACTIVITY,
];

/// The numbers with which this sound turns each expression control's value
/// into sound (`KERN-010`). A sound states all of them; one that leaves any
/// out is refused.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expression {
    pub arousal: ArousalExpression,
    pub dynamics: DynamicsExpression,
    pub vibrato_intensity: PeriodicIntensityExpression,
    pub tremolo_intensity: PeriodicIntensityExpression,
}

/// How this sound implements Arousal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArousalExpression {
    /// The strength at which negative Arousal acts, as a share of positive.
    pub negative_scale: f32,
    /// The share of the energy that negative richness removes and gives back
    /// to the remaining partials, 0 to 1. The retained-energy component
    /// control starts at its negative.
    pub retained_energy: f32,
    /// The boost of the highest prime band at full positive richness.
    pub richness_band_boost_max: f32,
    /// The doppelganger offset at full positive Arousal, as a fraction of the
    /// host partial's ERB (equivalent rectangular bandwidth).
    pub doppelganger_width_erb_fraction_max: f32,
    /// The power of positive Arousal that scales the doppelganger offset.
    pub doppelganger_width_exponent: f32,
    /// Each doppelganger's gain relative to its host at full positive
    /// Arousal; the gain grows as the square of positive Arousal.
    pub doppelganger_pair_energy_max: f32,
    /// The largest doppelganger gain relative to its host when Arousal and
    /// the doppelganger component add up.
    pub doppelganger_pair_energy_ceiling: f32,
    /// The brightness offset at Arousal +1, on the 0 to 200 brightness scale.
    pub brightness_offset_max: f32,
    /// The brightness offset that gives the full spectral tilt.
    pub brightness_tilt_divisor: f32,
    /// The power of the partial number applied at full spectral tilt.
    pub brightness_tilt_exponent: f32,
    /// The master gain change at Arousal +1, in decibels.
    pub master_gain_db_max: f32,
    /// How far Arousal moves resonator brightness toward its end of the scale.
    pub resonator_brightness_depth: f32,
    /// How far Arousal moves resonator decay toward its end of the scale.
    pub resonator_decay_depth: f32,
    pub host_shimmer_depth: f32,
    pub host_shimmer_rate_hz: f32,
    pub doppelganger_shimmer_depth: f32,
    pub doppelganger_shimmer_rate_hz: f32,
    pub doppelganger_jitter_depth: f32,
    pub doppelganger_jitter_rate_hz: f32,
}

impl ArousalExpression {
    /// The numbers the partial placement reads.
    pub fn placement_parameters(&self) -> dt_tuning::ArousalParameters {
        dt_tuning::ArousalParameters {
            richness_band_boost_max: self.richness_band_boost_max,
            doppelganger_width_erb_fraction_max: self.doppelganger_width_erb_fraction_max,
            doppelganger_width_exponent: self.doppelganger_width_exponent,
            doppelganger_pair_energy_max: self.doppelganger_pair_energy_max,
            doppelganger_pair_energy_ceiling: self.doppelganger_pair_energy_ceiling,
            brightness_offset_max: self.brightness_offset_max,
            brightness_tilt_divisor: self.brightness_tilt_divisor,
            brightness_tilt_exponent: self.brightness_tilt_exponent,
            master_gain_db_max: self.master_gain_db_max,
            host_shimmer_depth: self.host_shimmer_depth,
            host_shimmer_rate_hz: self.host_shimmer_rate_hz,
            doppelganger_shimmer_depth: self.doppelganger_shimmer_depth,
            doppelganger_shimmer_rate_hz: self.doppelganger_shimmer_rate_hz,
            doppelganger_jitter_depth: self.doppelganger_jitter_depth,
            doppelganger_jitter_rate_hz: self.doppelganger_jitter_rate_hz,
        }
    }
}

/// How this sound implements the dynamics control: at the control's top, each
/// setting moves this share of the way from where the sound has it toward the
/// end of its scale, and the master gain rises by this share.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicsExpression {
    pub master_gain_depth: f32,
    pub volume_depth: f32,
    pub brightness_depth: f32,
    pub decay_depth: f32,
}

/// How this sound implements vibrato intensity or tremolo intensity: the depth
/// at the control's top, and the rate, which runs from `rate_min_hz` just
/// above zero to `rate_max_hz` at the top.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodicIntensityExpression {
    pub depth_max: f32,
    pub rate_min_hz: f32,
    pub rate_max_hz: f32,
}

impl PeriodicIntensityExpression {
    /// The rate for a control value: zero at zero, else from `rate_min_hz`
    /// to `rate_max_hz` in proportion.
    fn rate_hz(&self, intensity: f32) -> f32 {
        if intensity <= 0.0 {
            0.0
        } else {
            self.rate_min_hz + (self.rate_max_hz - self.rate_min_hz) * intensity
        }
    }
}

/// One fault the MeloPresto Sound rules find in a sound: the value at `path`
/// and why it is refused. `message` is the sentence for logs, which
/// `Display` writes.
#[derive(Debug, Clone, PartialEq)]
pub struct MeloSoundDiagnostic {
    pub path: String,
    pub fault: MeloSoundFault,
    pub message: String,
}

/// Why the value at a diagnostic's path is refused.
#[derive(Debug, Clone, PartialEq)]
pub enum MeloSoundFault {
    /// The text is empty.
    Missing,
    /// The number is not finite.
    NotFinite,
    /// The number is not finite or is outside `min..=max`.
    OutOfRange { value: f32, min: f32, max: f32 },
    /// The number is larger than the number at `other_path`.
    Exceeds { value: f32, other_path: String, other: f32 },
    /// The prime-limit code is not one of `min..=max`.
    PrimeLimitOutOfRange { value: i32, min: i32, max: i32 },
    /// The Tone Diamond coordinate is outside `min..=max`; for `x` the range
    /// is the diamond's width at the stated `y`.
    ToneDiamondOutOfRange { value: f32, min: f32, max: f32 },
    /// The envelope (attack, decay, sustain and release) is all zeros: the
    /// sound leaves it out, and no number stands in for it.
    EnvelopeMissing,
}

impl MeloSoundDiagnostic {
    fn new(path: &str, fault: MeloSoundFault, message: impl Into<String>) -> Self {
        Self {
            path: path.to_string(),
            fault,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for MeloSoundDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub type ValidationResult = std::result::Result<(), Vec<MeloSoundDiagnostic>>;

impl MeloSound {
    /// The exciter mode's code: 0 impact, 1 continuous, 2 mic.
    pub fn exciter_kind(&self) -> u8 {
        self.exciter.type_id.round().clamp(0.0, 2.0) as u8
    }

    pub fn exciter_mode(&self) -> &'static str {
        EXCITER_MODE_NAMES[usize::from(self.exciter_kind())]
    }
    /// Master Volume (2032's "Level"), applied as the freeverb dry/wet level.
    pub fn volume(&self) -> f32 {
        self.global.volume
    }
    /// DSP controls for `ModalVoice::start`.
    pub fn voice_params(&self) -> VoiceParams {
        VoiceParams {
            exciter: self.exciter_kind(),
            impact_hardness: self.exciter.impact.hardness,
            cont_fade: self.exciter.continuous.fade,
            // 2032 ModeParameterPatcher: noisecf = ContinuousPitch².
            noise_cf: self.exciter.continuous.pitch * self.exciter.continuous.pitch,
            noise_q: self.exciter.continuous.q,
            mic: 1.0, // 2032 `s mic` is a performance control, not a preset field; unity default
            bow_adsr: self.exciter.bow.array(),
            noise_adsr: self.exciter.noise.array(),
            note_off_decay: self.resonator.note_off_decay,
            vib_amount: self.fx.vibrato.amount,
            vib_attack_ms: self.fx.vibrato.attack,
        }
    }
}

impl Tuning {
    pub fn tone_diamond(&self) -> ToneDiamond {
        self.tone_diamond
    }

    /// The current tuning these stored numbers state. The Tone Diamond point
    /// is clamped to the diamond, as [`ToneDiamond::controls`] reads it.
    pub fn dt_tuning(&self) -> std::result::Result<DtTuning, DtTuningError> {
        let point = self.tone_diamond.clamped();
        // A sound states its Reference Pitch (`KERN-002`: no chosen number
        // hides here). A value that is not positive is refused here.
        DtTuning::new(
            self.period_cents as f64,
            self.generator_cents as f64,
            self.reference_tone as f64,
            point.x,
            point.y,
        )
    }
}

// --- stated-state queries ----------------------------------------------------
//
// What a note would be under a stated state. These functions make no sound and
// keep nothing; the state is passed in for the one call. The sound-production
// component (`ModalEngine`) computes its own notes with the same arithmetic:
// `dt_tuning::lattice_frequency` for a frequency, which its
// [`ModalEngine::note_frequency`] and note-on replies read through
// `dt_tuning::dtf0_frequency` (`KERN-019`), and
// `dt_tuning::string_host_partials_into` for partials.

/// The pitch of a note under a stated tuning, as a frequency, with its parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteFrequency {
    /// The note's pitch in Hz.
    pub frequency_hz: f64,
    /// Period and generator steps from the Reference Pitch, in cents.
    pub tempered_cents: f64,
    /// The temperament's just-intonation value for this note, in cents, when
    /// the Tone Diamond's vertical coordinate pulls toward one.
    pub just_intonation_cents: Option<f64>,
    /// How far the note is pulled from the tempered to the just value, 0 to 1.
    pub just_intonation_weight: f64,
    /// Cents from the Reference Pitch after that pull.
    pub tuned_cents: f64,
}

/// The pitch, as a frequency in Hz, of the note at lattice position
/// `(n_per, n_gen)` under `tuning`. A Blue Axis bend is a transitory effect
/// and is not part of a note's pitch, so it is not included. The result
/// equals [`ModalEngine::note_frequency`] for the same note and tuning.
pub fn note_frequency(
    n_per: i32,
    n_gen: i32,
    tuning: &Tuning,
    ji_map: &Dtf0JiMap,
) -> Result<NoteFrequency> {
    let lattice = |name: &'static str, value: i32| {
        i16::try_from(value).map_err(|_| MeloSoundError::LatticeOutOfRange {
            name,
            value,
            min: i32::from(i16::MIN),
            max: i32::from(i16::MAX),
        })
    };
    let j = lattice("n_per", n_per)?;
    let k = lattice("n_gen", n_gen)?;
    let tuned = dt_tuning::lattice_frequency(j, k, &tuning.dt_tuning()?, ji_map);
    Ok(NoteFrequency {
        frequency_hz: tuned.f0_hz,
        tempered_cents: tuned.regular_cents,
        just_intonation_cents: tuned.ji_cents,
        just_intonation_weight: tuned.gamma_effective,
        tuned_cents: tuned.cents_total,
    })
}

/// The Reference Pitch, in Hz, after it moves by `delta_n_per` periods and
/// `delta_n_gen` generators under `tuning`. A result outside the Reference
/// Pitches a sound accepts ([`TUNING_REFERENCE_TONE`]) is refused, as the
/// sound-production component refuses it. [`ModalEngine::transpose_reference_by_lattice_interval`]
/// moves its Reference Pitch to this result (`KERN-019`). It asks for no memory.
pub fn transposed_reference_tone(delta_n_per: i32, delta_n_gen: i32, tuning: &Tuning) -> Result<f32> {
    let cents = (f64::from(tuning.period_cents) * f64::from(delta_n_per)
        + f64::from(tuning.generator_cents) * f64::from(delta_n_gen)) as f32;
    live_param_in(tuning.reference_tone * 2.0f32.powf(cents / 1200.0), &TUNING_REFERENCE_TONE)
}

/// How many cents the Blue Axis bends the note-class with generator count
/// `n_gen` when the axis stands at `blue_axis`: 0.0 for every note-class but
/// the Blue Notes, and at the middle of the axis. A position that is not
/// finite or lies outside [-1, +1] is refused, as
/// [`ModalEngine::set_blue_axis`] refuses it. The sound-production component
/// bends its voices by the same arithmetic ([`ModalEngine::blue_axis_delta_cents`],
/// `KERN-019`). It asks for no memory.
pub fn blue_axis_bend_cents(n_gen: i32, blue_axis: f32) -> Result<f64> {
    let blue_axis = live_param_in(blue_axis, &BLUE_AXIS)?;
    Ok(blue_axis_delta_for_voice(&BLUES_BLUE_AXIS, blue_axis, n_gen))
}

/// The frequency, in Hz, at which the note at lattice position
/// `(n_per, n_gen)` sounds under `tuning` with the Blue Axis at `blue_axis`:
/// its pitch bent by [`blue_axis_bend_cents`]. The sound-production component
/// starts its voices at this frequency, by the same calculation (`KERN-019`).
/// A position the 2032 note table does not hold is refused with
/// [`MeloSoundError::LatticeOutOfRange`], which states the range the table
/// holds, as [`ModalEngine::note_frequency`] refuses it; a Blue Axis position
/// outside [-1, +1] is refused as [`ModalEngine::set_blue_axis`] refuses it.
/// It asks for no memory.
pub fn sounding_frequency(
    n_per: i32,
    n_gen: i32,
    tuning: &Tuning,
    ji_map: &Dtf0JiMap,
    blue_axis: f32,
) -> Result<f64> {
    let note = dtf0_note_at(n_per, n_gen)?;
    let blue_axis = live_param_in(blue_axis, &BLUE_AXIS)?;
    Ok(dtf0_sounding(note, &tuning.dt_tuning()?, ji_map, &BLUES_BLUE_AXIS, blue_axis)?.f0_hz)
}

/// The five settings of a MeloPresto Sound that set how loud each partial is
/// and how long it rings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartialShaping {
    pub pluck_position: f32,
    pub pluck_size: f32,
    pub brightness: f32,
    pub material: f32,
    pub decay: f32,
}

impl PartialShaping {
    pub fn of(sound: &MeloSound) -> Self {
        Self {
            pluck_position: sound.exciter.pluck.position,
            pluck_size: sound.exciter.pluck.size,
            brightness: sound.resonator.brightness,
            material: sound.resonator.material,
            decay: sound.resonator.decay,
        }
    }
}

/// One partial of a note under a stated tuning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotePartial {
    /// The partial's number in the harmonic series (1 is the fundamental).
    pub partial: usize,
    /// The partial's lattice position relative to the note, from the temperament.
    pub n_per: i32,
    pub n_gen: i32,
    pub frequency_hz: f32,
    /// The resonator-mode gain and decay rate the sound's settings give this
    /// partial; `None` when no settings were stated.
    pub gain: Option<f32>,
    pub decay_rate_hz: Option<f32>,
}

/// The partials a note with fundamental `fundamental_hz` would have under
/// `tuning` in `temperament`, written into `out`. With a sound's `shaping`
/// each partial also carries its gain and decay rate; without it, position
/// and frequency only. Arousal is not applied: how an instrument implements
/// Arousal is its own (`KERN-010`). No partial is dropped for a sample rate.
///
/// The function asks for no memory when `scratch` was made by
/// [`StringModeScratch::with_capacity`] and `out` has room for every entry of
/// [`dt_tuning::PARTIALS_2032`], so a component that renders audio may call it
/// while it renders (`RT-001`).
pub fn note_partials(
    fundamental_hz: f32,
    tuning: &Tuning,
    temperament: &Temperament,
    shaping: Option<&PartialShaping>,
    scratch: &mut StringModeScratch,
    out: &mut Vec<NotePartial>,
) {
    // Frequencies do not depend on the shaping settings, so a plain string
    // stands in when none are stated.
    let plain = PartialShaping {
        pluck_position: 50.0,
        pluck_size: 100.0,
        brightness: 0.0,
        material: 0.0,
        decay: 100.0,
    };
    let settings = shaping.unwrap_or(&plain);
    out.clear();
    let placed = dt_tuning::string_host_partials_into(
        StringModeInputs {
            lambda: tuning.tone_diamond().controls().lambda,
            period_cents: tuning.period_cents,
            generator_cents: tuning.generator_cents,
            prime_limit: tuning.prime_limit,
            pluck_position: settings.pluck_position,
            pluck_size: settings.pluck_size,
            brightness: settings.brightness,
            arousal: None,
            material: settings.material,
            decay: settings.decay,
            n_period: &temperament.partials.n_period,
            n_generator: &temperament.partials.n_generator,
        },
        fundamental_hz,
        dt_tuning::PARTIALS_2032.len(),
        f32::INFINITY,
        scratch,
    );
    for partial in placed {
        let position = (
            temperament.partials.n_period.get(partial.partial - 1),
            temperament.partials.n_generator.get(partial.partial - 1),
        );
        if let (Some(Some(n_per)), Some(Some(n_gen))) = position {
            out.push(NotePartial {
                partial: partial.partial,
                n_per: *n_per,
                n_gen: *n_gen,
                frequency_hz: partial.freq_hz,
                gain: shaping.map(|_| partial.gain),
                decay_rate_hz: shaping.map(|_| partial.rate_hz),
            });
        }
    }
}

// --- Blue Axis --------------------------------------------------------------
// The generic types and evaluator live in `dt-tuning::blue_axis`; this section
// is the MeloPresto layer: the canonical blues dataset (the only dataset) and, below
// in `ModalEngine`, the engine state and per-voice application.

/// The canonical MeloPresto blues dataset for the Blue Axis.
///
/// Source: `melo-papers/Research/blue_axis/The_Blue_Axis.md` (owner-corrected 2026-07-24) via
/// `Plans/Blue_Axis_Code_Prompt.md` §3.1 (owner decisions D-BA4/D-BA5/D-BA6).
/// The three blue notes are the MeloPresto classes **Me** (the blue third, nGen −5),
/// **Te** (the blue seventh, nGen −4), and **Fi** (the blue fifth, nGen +4).
/// One dimensionless axis position `t ∈ [-1, +1]` drives all three per-note
/// functions at once; every other note class — the diatonic seven, Le, Di, and
/// the rest of the 21 — is untouched at every `t`.
///
/// Positions are binding as printed in `Blue Axis.md`: Far Left −1.000,
/// Left −0.474 (Kubik's septimal reading), Center 0.000 (the shipping
/// tempered rest), Near Right +0.153 (Cutting), Mid Right +0.445 (Pfleiderer /
/// van der Merwe's neutral reading), Far Right +1.000. Targets are exact
/// whole-number ratios (full-precision `1200·log2(ratio)` cents, never display
/// rounding) or the tempered center; per D-BA5 each function yields a
/// deviation (Δ cents) from the class's *current* tempered pitch, with the
/// ratio anchors authored against the shipping default centers
/// (Me 300 ¢, Te 1000 ¢, Fi 600 ¢ above Do), so center is a bit-exact no-op in
/// any tuning and the alignment is exactly just in the shipping default.
///
/// In the default tuning, Me and Te are a pure 3/2 fifth apart at each
/// non-center alignment. Fi reverses direction and reaches 7/5 at both
/// −0.474 and +0.153.
///
/// Me (nGen −5) and Ri (nGen +7) are distinct note-classes with separate
/// buttons wherever both are visible. At Center in 12-edo they sound alike
/// in the same register. The Blue Axis bends Me and leaves Ri unchanged,
/// including when Ri is the raised ninth of the Hendrix chord (NAM-001).
///
/// Machine-readable conformance copy: `tests/fixtures/blue_axis_blues_dataset.json`
/// (locked to this const by test).
pub fn blues_blue_axis_maps() -> &'static [BlueAxisClassMap] {
    &BLUES_BLUE_AXIS_MAPS
}

/// The canonical Blue Axis alignment positions (dimensionless axis-units in
/// [-1, +1]), ascending — the single source of truth for where the JI landings
/// sit on the axis. All three blue classes share these six positions; a caller
/// that marks them on a control reads them here instead of copying the list.
pub fn blues_blue_axis_alignment_positions() -> Vec<f32> {
    BLUES_BLUE_AXIS_MAPS
        .first()
        .map(|map| map.alignments.iter().map(|a| a.position as f32).collect())
        .unwrap_or_default()
}

/// Whether the note class with generator coordinate `n_gen` is one of the
/// Blue Notes, the classes the Blue Axis bends (Me, Te and Fi).
pub fn blues_blue_axis_is_blue_class(n_gen: i16) -> bool {
    BLUES_BLUE_AXIS_MAPS
        .iter()
        .any(|map| i16::from(map.n_gen) == n_gen)
}

const BLUES_ME_ALIGNMENTS: [BlueAxisAlignment; 6] = [
    BlueAxisAlignment {
        position: -1.0,
        target: BlueAxisTarget::Ratio { num: 8, den: 7 },
        delta_cents: -68.82590646912502,
    },
    BlueAxisAlignment {
        position: -0.474,
        target: BlueAxisTarget::Ratio { num: 7, den: 6 },
        delta_cents: -33.12909439626236,
    },
    BlueAxisAlignment {
        position: 0.0,
        target: BlueAxisTarget::TemperedCenter,
        delta_cents: 0.0,
    },
    BlueAxisAlignment {
        position: 0.153,
        target: BlueAxisTarget::Ratio { num: 6, den: 5 },
        delta_cents: 15.641287000552552,
    },
    BlueAxisAlignment {
        position: 0.445,
        target: BlueAxisTarget::Ratio { num: 11, den: 9 },
        delta_cents: 47.40794063398198,
    },
    BlueAxisAlignment {
        position: 1.0,
        target: BlueAxisTarget::Ratio { num: 81, den: 64 },
        delta_cents: 107.82000346154967,
    },
];

const BLUES_TE_ALIGNMENTS: [BlueAxisAlignment; 6] = [
    BlueAxisAlignment {
        position: -1.0,
        target: BlueAxisTarget::Ratio { num: 12, den: 7 },
        delta_cents: -66.87090560373758,
    },
    BlueAxisAlignment {
        position: -0.474,
        target: BlueAxisTarget::Ratio { num: 7, den: 4 },
        delta_cents: -31.174093530875098,
    },
    BlueAxisAlignment {
        position: 0.0,
        target: BlueAxisTarget::TemperedCenter,
        delta_cents: 0.0,
    },
    BlueAxisAlignment {
        position: 0.153,
        target: BlueAxisTarget::Ratio { num: 9, den: 5 },
        delta_cents: 17.5962878659401,
    },
    BlueAxisAlignment {
        position: 0.445,
        target: BlueAxisTarget::Ratio { num: 11, den: 6 },
        delta_cents: 49.3629414993693,
    },
    BlueAxisAlignment {
        position: 1.0,
        target: BlueAxisTarget::Ratio { num: 243, den: 128 },
        delta_cents: 109.77500432693705,
    },
];

const BLUES_FI_ALIGNMENTS: [BlueAxisAlignment; 6] = [
    BlueAxisAlignment {
        position: -1.0,
        target: BlueAxisTarget::Ratio { num: 10, den: 7 },
        delta_cents: 17.487807395709865,
    },
    BlueAxisAlignment {
        position: -0.474,
        target: BlueAxisTarget::Ratio { num: 7, den: 5 },
        delta_cents: -17.48780739570998,
    },
    BlueAxisAlignment {
        position: 0.0,
        target: BlueAxisTarget::TemperedCenter,
        delta_cents: 0.0,
    },
    BlueAxisAlignment {
        position: 0.153,
        target: BlueAxisTarget::Ratio { num: 7, den: 5 },
        delta_cents: -17.48780739570998,
    },
    BlueAxisAlignment {
        position: 0.445,
        target: BlueAxisTarget::Ratio { num: 11, den: 8 },
        delta_cents: -48.68205763524327,
    },
    BlueAxisAlignment {
        position: 1.0,
        target: BlueAxisTarget::Ratio { num: 15, den: 11 },
        delta_cents: -63.049227634534645,
    },
];

/// The evaluator of the blues dataset. The dataset's tests check it once
/// (`BlueAxisEvaluator::from_maps` accepts it, and each stated deviation is
/// the computed one), so evaluation checks nothing and the evaluator is a
/// plain value no first caller has to build (`RT-001`).
static BLUES_BLUE_AXIS: BlueAxisEvaluator<'static> = BlueAxisEvaluator::from_checked_maps(&BLUES_BLUE_AXIS_MAPS);

static BLUES_BLUE_AXIS_MAPS: [BlueAxisClassMap; 3] = [
    // Me — the blue third (nGen −5), anchored to the 300 ¢ shipping center.
    BlueAxisClassMap {
        n_gen: -5,
        center_cents: 300.0,
        alignments: &BLUES_ME_ALIGNMENTS,
    },
    // Te — the blue seventh (nGen −4), anchored to the 1000 ¢ shipping center.
    BlueAxisClassMap {
        n_gen: -4,
        center_cents: 1000.0,
        alignments: &BLUES_TE_ALIGNMENTS,
    },
    // Fi — the blue fifth (nGen +4), anchored to the 600 ¢ shipping center.
    BlueAxisClassMap {
        n_gen: 4,
        center_cents: 600.0,
        alignments: &BLUES_FI_ALIGNMENTS,
    },
];

/// A MeloPresto Sound number: a JSON number and nothing else. A list is
/// refused ([`read_melo_sound_str`] names its path).
fn de_scalar<'de, D>(d: D) -> std::result::Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    f32::deserialize(d)
}

/// The path of the first list of numbers in a MeloPresto Sound's JSON, if any
/// (2032's `[value, ramp]` form).
fn first_number_list(value: &Value, path: &str) -> Option<String> {
    match value {
        Value::Array(items) if items.first().is_some_and(Value::is_number) => Some(path.to_string()),
        Value::Object(fields) => fields.iter().find_map(|(key, field)| {
            let field_path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
            first_number_list(field, &field_path)
        }),
        _ => None,
    }
}

// --- loaders ---------------------------------------------------------------

pub fn read_melo_sound_str(contents: &str) -> Result<MeloSound> {
    serde_json::from_str(contents).map_err(|error| {
        // A number written as a 2032 list gets its own refusal, naming where.
        match serde_json::from_str::<Value>(contents).ok().and_then(|value| first_number_list(&value, "")) {
            Some(path) => MeloSoundError::NumberWrittenAsList { path },
            None => MeloSoundError::SoundUnreadable(error),
        }
    })
}

pub fn melo_sound_to_string(snd: &MeloSound) -> Result<String> {
    let mut out = serde_json::to_string_pretty(snd).map_err(MeloSoundError::SoundUnwritable)?;
    out.push('\n');
    Ok(out)
}

/// The sound library as an app hands it to the Kernel, which opens no files:
/// the text of every temperament, body and MeloPresto Sound file, each
/// unchanged, in the order the app lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundLibraryText {
    pub temperaments: Vec<String>,
    pub bodies: Vec<String>,
    /// `(file name, file text)` per MeloPresto Sound.
    pub sounds: Vec<(String, String)>,
}

/// Read the sound-library text, one JSON text of the form
/// `{"temperaments": [file text, ...], "bodies": [file text, ...],
/// "sounds": [{"file_name": name, "text": file text}, ...]}`.
pub fn read_sound_library_text(text: &str) -> Result<SoundLibraryText> {
    let value: Value = serde_json::from_str(text).map_err(MeloSoundError::LibraryTextUnreadable)?;
    let invalid = |name| MeloSoundError::LibraryTextMemberInvalid { name };
    let strings = |name: &'static str| -> Result<Vec<String>> {
        value
            .get(name)
            .and_then(Value::as_array)
            .ok_or(invalid(name))?
            .iter()
            .map(|item| item.as_str().map(str::to_string).ok_or(invalid(name)))
            .collect()
    };
    let temperaments = strings("temperaments")?;
    let bodies = strings("bodies")?;
    let sounds = value
        .get("sounds")
        .and_then(Value::as_array)
        .ok_or(invalid("sounds"))?
        .iter()
        .map(|item| {
            let member = |name: &'static str| {
                item.get(name).and_then(Value::as_str).map(str::to_string).ok_or(invalid(name))
            };
            Ok((member("file_name")?, member("text")?))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SoundLibraryText { temperaments, bodies, sounds })
}

pub fn read_body_str(contents: &str) -> Result<Body> {
    serde_json::from_str(contents).map_err(MeloSoundError::BodyUnreadable)
}
/// Read a temperament file's text. A text that states no `comma_5limit`, or
/// one that does not hold three numbers, is refused.
pub fn read_temperament_str(contents: &str) -> Result<Temperament> {
    let resource: Value = serde_json::from_str(contents).map_err(MeloSoundError::TemperamentUnreadable)?;
    match resource.get("comma_5limit") {
        None => return Err(MeloSoundError::TemperamentCommaMissing),
        Some(Value::Array(values)) if values.len() != 3 => {
            return Err(MeloSoundError::TemperamentCommaShape { length: values.len() })
        }
        Some(_) => {}
    }
    serde_json::from_str(contents).map_err(MeloSoundError::TemperamentUnreadable)
}

// --- validation --------------------------------------------------------------

pub fn validate_melo_sound(snd: &MeloSound) -> ValidationResult {
    let mut diagnostics = Vec::new();

    require_non_empty(
        &mut diagnostics,
        "meta.name",
        &snd.meta.name,
        "MeloPresto Sound name must not be empty",
    );
    require_non_empty(
        &mut diagnostics,
        "melosound_version",
        &snd.melo_sound_version,
        "MeloPresto Sound version must not be empty",
    );
    require_non_empty(
        &mut diagnostics,
        "tuning.temperament",
        &snd.tuning.temperament,
        "temperament must not be empty",
    );
    require_non_empty(
        &mut diagnostics,
        "body.model",
        &snd.body.model,
        "body model must not be empty",
    );

    // The period and the Reference Pitch frequency have one range each, the
    // live-parameter row's: a sound file states only a tuning that the live
    // controls can reach (owner decision 2026-11-19).
    validate_range(
        &mut diagnostics,
        "tuning.period_cents",
        snd.tuning.period_cents,
        TUNING_PERIOD_CENTS.min,
        TUNING_PERIOD_CENTS.max,
        "period cents",
        "",
    );
    require_finite(
        &mut diagnostics,
        "tuning.generator_cents",
        snd.tuning.generator_cents,
        "generator cents must be finite",
    );
    validate_range(
        &mut diagnostics,
        "tuning.reference_tone",
        snd.tuning.reference_tone,
        TUNING_REFERENCE_TONE.min,
        TUNING_REFERENCE_TONE.max,
        "reference tone",
        " Hz",
    );
    if !(TUNING_PRIME_LIMIT.min..=TUNING_PRIME_LIMIT.max).contains(&(snd.tuning.prime_limit as f32)) {
        diagnostics.push(MeloSoundDiagnostic::new(
            "tuning.prime_limit",
            MeloSoundFault::PrimeLimitOutOfRange {
                value: snd.tuning.prime_limit,
                min: TUNING_PRIME_LIMIT.min as i32,
                max: TUNING_PRIME_LIMIT.max as i32,
            },
            format!("prime limit must be {}", prime_limit_codes_text()),
        ));
    }

    validate_tone_diamond(&mut diagnostics, snd.tuning.tone_diamond);
    for (path, envelope) in [("exciter.bow", &snd.exciter.bow), ("exciter.noise", &snd.exciter.noise)] {
        if envelope.array() == [0.0; 4] {
            diagnostics.push(MeloSoundDiagnostic::new(
                path,
                MeloSoundFault::EnvelopeMissing,
                format!("{path} states no envelope: attack, decay, sustain and release are all zero"),
            ));
        }
    }
    validate_range(
        &mut diagnostics,
        "exciter.type_id",
        snd.exciter.type_id,
        EXCITER_MODE.min,
        EXCITER_MODE.max,
        "exciter type id",
        "",
    );
    validate_range(
        &mut diagnostics,
        "global.volume",
        snd.global.volume,
        GLOBAL_VOLUME.min,
        GLOBAL_VOLUME.max,
        "volume",
        "",
    );
    validate_range(
        &mut diagnostics,
        "fx.reverb.mix",
        snd.fx.reverb.mix,
        REVERB_MIX.min,
        REVERB_MIX.max,
        "reverb mix",
        "",
    );
    validate_range(
        &mut diagnostics,
        "fx.reverb.damping",
        snd.fx.reverb.damping,
        REVERB_DAMPING.min,
        REVERB_DAMPING.max,
        "reverb damping",
        "",
    );
    validate_range(
        &mut diagnostics,
        "fx.reverb.room_size",
        snd.fx.reverb.room_size,
        REVERB_ROOM_SIZE.min,
        REVERB_ROOM_SIZE.max,
        "reverb room size",
        "",
    );
    let pluck_position = snd.exciter.pluck.position;
    if !pluck_position.is_finite()
        || !(EXCITER_PLUCK_POSITION.min..=EXCITER_PLUCK_POSITION.max).contains(&pluck_position)
    {
        diagnostics.push(MeloSoundDiagnostic::new(
            "exciter.pluck.position",
            MeloSoundFault::OutOfRange {
                value: pluck_position,
                min: EXCITER_PLUCK_POSITION.min,
                max: EXCITER_PLUCK_POSITION.max,
            },
            "pluck position percent is outside the playable span",
        ));
    }
    validate_range(
        &mut diagnostics,
        "exciter.pluck.size",
        snd.exciter.pluck.size,
        EXCITER_PLUCK_SIZE.min,
        EXCITER_PLUCK_SIZE.max,
        "pluck size",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.impact.hardness",
        snd.exciter.impact.hardness,
        EXCITER_IMPACT_HARDNESS.min,
        EXCITER_IMPACT_HARDNESS.max,
        "impact hardness",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.continuous.fade",
        snd.exciter.continuous.fade,
        EXCITER_CONTINUOUS_FADE.min,
        EXCITER_CONTINUOUS_FADE.max,
        "continuous fade",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.continuous.pitch",
        snd.exciter.continuous.pitch,
        EXCITER_CONTINUOUS_PITCH.min,
        EXCITER_CONTINUOUS_PITCH.max,
        "continuous pitch",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.continuous.q",
        snd.exciter.continuous.q,
        EXCITER_CONTINUOUS_Q.min,
        EXCITER_CONTINUOUS_Q.max,
        "continuous q",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.bow.attack",
        snd.exciter.bow.attack,
        EXCITER_BOW_ATTACK_MS.min,
        EXCITER_BOW_ATTACK_MS.max,
        "bow attack",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "exciter.bow.decay",
        snd.exciter.bow.decay,
        EXCITER_BOW_DECAY_MS.min,
        EXCITER_BOW_DECAY_MS.max,
        "bow decay",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "exciter.bow.sustain",
        snd.exciter.bow.sustain,
        EXCITER_BOW_SUSTAIN.min,
        EXCITER_BOW_SUSTAIN.max,
        "bow sustain",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.bow.release",
        snd.exciter.bow.release,
        EXCITER_BOW_RELEASE_MS.min,
        EXCITER_BOW_RELEASE_MS.max,
        "bow release",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "exciter.noise.attack",
        snd.exciter.noise.attack,
        EXCITER_NOISE_ATTACK_MS.min,
        EXCITER_NOISE_ATTACK_MS.max,
        "noise attack",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "exciter.noise.decay",
        snd.exciter.noise.decay,
        EXCITER_NOISE_DECAY_MS.min,
        EXCITER_NOISE_DECAY_MS.max,
        "noise decay",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "exciter.noise.sustain",
        snd.exciter.noise.sustain,
        EXCITER_NOISE_SUSTAIN.min,
        EXCITER_NOISE_SUSTAIN.max,
        "noise sustain",
        "",
    );
    validate_range(
        &mut diagnostics,
        "exciter.noise.release",
        snd.exciter.noise.release,
        EXCITER_NOISE_RELEASE_MS.min,
        EXCITER_NOISE_RELEASE_MS.max,
        "noise release",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "resonator.brightness",
        snd.resonator.brightness,
        RESONATOR_BRIGHTNESS.min,
        RESONATOR_BRIGHTNESS.max,
        "brightness",
        "",
    );
    validate_range(
        &mut diagnostics,
        "resonator.material",
        snd.resonator.material,
        RESONATOR_MATERIAL.min,
        RESONATOR_MATERIAL.max,
        "material",
        "",
    );
    validate_range(
        &mut diagnostics,
        "resonator.decay",
        snd.resonator.decay,
        RESONATOR_DECAY.min,
        RESONATOR_DECAY.max,
        "decay",
        "",
    );
    validate_range(
        &mut diagnostics,
        "resonator.note_off_decay",
        snd.resonator.note_off_decay,
        RESONATOR_NOTE_OFF_DECAY.min,
        RESONATOR_NOTE_OFF_DECAY.max,
        "note-off decay",
        "",
    );
    validate_range(
        &mut diagnostics,
        "body.xfade",
        snd.body.xfade,
        BODY_XFADE.min,
        BODY_XFADE.max,
        "body xfade",
        "",
    );
    validate_range(
        &mut diagnostics,
        "fx.vibrato.amount",
        snd.fx.vibrato.amount,
        VIBRATO_AMOUNT.min,
        VIBRATO_AMOUNT.max,
        "vibrato amount",
        "",
    );
    validate_range(
        &mut diagnostics,
        "fx.vibrato.attack",
        snd.fx.vibrato.attack,
        VIBRATO_ATTACK.min,
        VIBRATO_ATTACK.max,
        "vibrato attack",
        " ms",
    );
    validate_range(
        &mut diagnostics,
        "fx.vibrato.speed",
        snd.fx.vibrato.speed,
        VIBRATO_SPEED.min,
        VIBRATO_SPEED.max,
        "vibrato speed",
        " Hz",
    );
    validate_expression(&mut diagnostics, &snd.expression);
    // The one tuning scalar with no downstream clamp: generator_cents flows
    // straight into DtTuning, so a malformed preset must be caught here.
    let generator_cents = snd.tuning.generator_cents;
    if !generator_cents.is_finite() || !(TUNING_GENERATOR_CENTS.min..=TUNING_GENERATOR_CENTS.max).contains(&generator_cents) {
        diagnostics.push(MeloSoundDiagnostic::new(
            "tuning.generator_cents",
            MeloSoundFault::OutOfRange {
                value: generator_cents,
                min: TUNING_GENERATOR_CENTS.min,
                max: TUNING_GENERATOR_CENTS.max,
            },
            format!(
                "generator cents must be between {} and {}",
                TUNING_GENERATOR_CENTS.min, TUNING_GENERATOR_CENTS.max
            ),
        ));
    }

    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Each number a sound states for its expression controls must be finite and
/// inside the range below; vibrato depth stays inside the range of
/// `fx.vibrato.amount` and every rate inside the range of `fx.vibrato.speed`.
fn validate_expression(diagnostics: &mut Vec<MeloSoundDiagnostic>, expression: &Expression) {
    // Marks the one number whose range is the vibrato amount's own.
    const VIBRATO_AMOUNT_RANGE: &str = "vibrato amount range";
    let arousal = &expression.arousal;
    let dynamics = &expression.dynamics;
    // Each entry is a range and the unit its sentence names after the range.
    let unit = (0.0, 1.0, "");
    // The placement divides by these two, so they stay clear of zero.
    let positive_share = (0.01, 1.0, "");
    let rate = (VIBRATO_SPEED.min, VIBRATO_SPEED.max, " Hz");
    let numbers = [
        ("expression.arousal.negative_scale", arousal.negative_scale, unit),
        ("expression.arousal.retained_energy", arousal.retained_energy, unit),
        (
            "expression.arousal.richness_band_boost_max",
            arousal.richness_band_boost_max,
            (0.0, 10.0, ""),
        ),
        (
            "expression.arousal.doppelganger_width_erb_fraction_max",
            arousal.doppelganger_width_erb_fraction_max,
            positive_share,
        ),
        (
            "expression.arousal.doppelganger_width_exponent",
            arousal.doppelganger_width_exponent,
            (0.25, 4.0, ""),
        ),
        (
            "expression.arousal.doppelganger_pair_energy_max",
            arousal.doppelganger_pair_energy_max,
            positive_share,
        ),
        (
            "expression.arousal.doppelganger_pair_energy_ceiling",
            arousal.doppelganger_pair_energy_ceiling,
            unit,
        ),
        (
            "expression.arousal.brightness_offset_max",
            arousal.brightness_offset_max,
            (-200.0, 200.0, ""),
        ),
        (
            "expression.arousal.brightness_tilt_divisor",
            arousal.brightness_tilt_divisor,
            (1.0, 200.0, ""),
        ),
        (
            "expression.arousal.brightness_tilt_exponent",
            arousal.brightness_tilt_exponent,
            (0.0, 2.0, ""),
        ),
        (
            "expression.arousal.master_gain_db_max",
            arousal.master_gain_db_max,
            (-24.0, 24.0, " dB"),
        ),
        (
            "expression.arousal.resonator_brightness_depth",
            arousal.resonator_brightness_depth,
            unit,
        ),
        ("expression.arousal.resonator_decay_depth", arousal.resonator_decay_depth, unit),
        ("expression.arousal.host_shimmer_depth", arousal.host_shimmer_depth, unit),
        ("expression.arousal.host_shimmer_rate_hz", arousal.host_shimmer_rate_hz, rate),
        (
            "expression.arousal.doppelganger_shimmer_depth",
            arousal.doppelganger_shimmer_depth,
            unit,
        ),
        (
            "expression.arousal.doppelganger_shimmer_rate_hz",
            arousal.doppelganger_shimmer_rate_hz,
            rate,
        ),
        (
            "expression.arousal.doppelganger_jitter_depth",
            arousal.doppelganger_jitter_depth,
            unit,
        ),
        (
            "expression.arousal.doppelganger_jitter_rate_hz",
            arousal.doppelganger_jitter_rate_hz,
            rate,
        ),
        ("expression.dynamics.master_gain_depth", dynamics.master_gain_depth, unit),
        ("expression.dynamics.volume_depth", dynamics.volume_depth, unit),
        ("expression.dynamics.brightness_depth", dynamics.brightness_depth, unit),
        ("expression.dynamics.decay_depth", dynamics.decay_depth, unit),
        (
            "expression.vibrato_intensity.depth_max",
            expression.vibrato_intensity.depth_max,
            (VIBRATO_AMOUNT.min, VIBRATO_AMOUNT.max, VIBRATO_AMOUNT_RANGE),
        ),
        (
            "expression.vibrato_intensity.rate_min_hz",
            expression.vibrato_intensity.rate_min_hz,
            rate,
        ),
        (
            "expression.vibrato_intensity.rate_max_hz",
            expression.vibrato_intensity.rate_max_hz,
            rate,
        ),
        ("expression.tremolo_intensity.depth_max", expression.tremolo_intensity.depth_max, unit),
        (
            "expression.tremolo_intensity.rate_min_hz",
            expression.tremolo_intensity.rate_min_hz,
            rate,
        ),
        (
            "expression.tremolo_intensity.rate_max_hz",
            expression.tremolo_intensity.rate_max_hz,
            rate,
        ),
    ];
    for (path, value, (min, max, unit)) in numbers {
        if !value.is_finite() {
            diagnostics.push(MeloSoundDiagnostic::new(
                path,
                MeloSoundFault::NotFinite,
                format!("{path} must be finite"),
            ));
        } else if value < min || value > max {
            diagnostics.push(MeloSoundDiagnostic::new(
                path,
                MeloSoundFault::OutOfRange { value, min, max },
                if unit == VIBRATO_AMOUNT_RANGE {
                    format!("{path} must lie within the vibrato amount range, {min} to {max}")
                } else {
                    format!("{path} must be between {min} and {max}{unit}")
                },
            ));
        }
    }
    for (path, periodic) in [
        ("expression.vibrato_intensity", &expression.vibrato_intensity),
        ("expression.tremolo_intensity", &expression.tremolo_intensity),
    ] {
        if periodic.rate_min_hz > periodic.rate_max_hz {
            diagnostics.push(MeloSoundDiagnostic::new(
                &format!("{path}.rate_min_hz"),
                MeloSoundFault::Exceeds {
                    value: periodic.rate_min_hz,
                    other_path: format!("{path}.rate_max_hz"),
                    other: periodic.rate_max_hz,
                },
                format!("{path}.rate_min_hz must not exceed {path}.rate_max_hz"),
            ));
        }
    }
    if arousal.doppelganger_pair_energy_max > arousal.doppelganger_pair_energy_ceiling {
        diagnostics.push(MeloSoundDiagnostic::new(
            "expression.arousal.doppelganger_pair_energy_max",
            MeloSoundFault::Exceeds {
                value: arousal.doppelganger_pair_energy_max,
                other_path: "expression.arousal.doppelganger_pair_energy_ceiling".into(),
                other: arousal.doppelganger_pair_energy_ceiling,
            },
            "expression.arousal.doppelganger_pair_energy_max must not exceed expression.arousal.doppelganger_pair_energy_ceiling",
        ));
    }
}

fn require_non_empty(
    diagnostics: &mut Vec<MeloSoundDiagnostic>,
    path: &str,
    value: &str,
    message: &str,
) {
    if value.trim().is_empty() {
        diagnostics.push(MeloSoundDiagnostic::new(path, MeloSoundFault::Missing, message));
    }
}

fn require_finite(
    diagnostics: &mut Vec<MeloSoundDiagnostic>,
    path: &str,
    value: f32,
    message: &str,
) {
    if !value.is_finite() {
        diagnostics.push(MeloSoundDiagnostic::new(path, MeloSoundFault::NotFinite, message));
    }
}

/// Refuse `value` at `path` unless it is finite and inside `min..=max`. The
/// sentence names the number (`subject`) and states the range from `min` and
/// `max`, followed by `unit` (empty, or a unit with its leading space).
fn validate_range(
    diagnostics: &mut Vec<MeloSoundDiagnostic>,
    path: &str,
    value: f32,
    min: f32,
    max: f32,
    subject: &str,
    unit: &str,
) {
    if !value.is_finite() || value < min || value > max {
        diagnostics.push(MeloSoundDiagnostic::new(
            path,
            MeloSoundFault::OutOfRange { value, min, max },
            format!("{subject} must be between {min} and {max}{unit}"),
        ));
    }
}

fn validate_tone_diamond(diagnostics: &mut Vec<MeloSoundDiagnostic>, tone_diamond: ToneDiamond) {
    let y = tone_diamond.y;
    let x = tone_diamond.x;
    if !x.is_finite() || !y.is_finite() {
        diagnostics.push(MeloSoundDiagnostic::new(
            "tuning.tone_diamond",
            MeloSoundFault::NotFinite,
            "Tone Diamond coordinates must be finite",
        ));
        return;
    }
    if !(TONE_DIAMOND_Y.min..=TONE_DIAMOND_Y.max).contains(&y) {
        diagnostics.push(MeloSoundDiagnostic::new(
            "tuning.tone_diamond.y",
            MeloSoundFault::ToneDiamondOutOfRange {
                value: y,
                min: TONE_DIAMOND_Y.min,
                max: TONE_DIAMOND_Y.max,
            },
            format!(
                "Tone Diamond y must be between {} and {}",
                TONE_DIAMOND_Y.min, TONE_DIAMOND_Y.max
            ),
        ));
    }
    let (x_min, x_max) = tone_diamond_x_range(y);
    if x < x_min || x > x_max {
        diagnostics.push(MeloSoundDiagnostic::new(
            "tuning.tone_diamond.x",
            MeloSoundFault::ToneDiamondOutOfRange { value: x, min: x_min, max: x_max },
            "Tone Diamond x must be inside the visible diamond for the current y",
        ));
    }
}

// --- mode placement (cents → Hz) ------------------------------------------

/// Largest prime factor of `n` (for the DTSpectrum prime-limit mask).
/// Adapter: project a MeloPresto Sound preset + temperament into the generic
/// [`dt_tuning::StringModeInputs`] and place the partials via `dt-tuning`.
pub fn string_modes(
    snd: &MeloSound,
    temp: &Temperament,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
) -> Vec<ResonatorMode> {
    string_modes_with_arousal(
        snd,
        temp,
        f0_hz,
        max_partials,
        sr_hz,
        None,
        ArousalComponentControls::default(),
    )
}

fn string_modes_with_arousal(
    snd: &MeloSound,
    temp: &Temperament,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
    arousal: Option<f32>,
    arousal_components: ArousalComponentControls,
) -> Vec<ResonatorMode> {
    let mut scratch = StringModeScratch::with_capacity(max_partials);
    let mut out = Vec::with_capacity(max_partials);
    string_modes_with_arousal_into(
        snd,
        temp,
        f0_hz,
        max_partials,
        sr_hz,
        arousal,
        arousal_components,
        &mut scratch,
        &mut out,
    );
    out
}

/// Allocation-free placement used by the live engine paths (note-on, retune):
/// the same projection as [`string_modes_with_arousal`], written into `out`
/// through the caller's preallocated `scratch` (RT-001, RT-003).
#[allow(clippy::too_many_arguments)]
fn string_modes_with_arousal_into(
    snd: &MeloSound,
    temp: &Temperament,
    f0_hz: f32,
    max_partials: usize,
    sr_hz: f32,
    arousal: Option<f32>,
    arousal_components: ArousalComponentControls,
    scratch: &mut StringModeScratch,
    out: &mut Vec<ResonatorMode>,
) {
    let arousal_components = arousal_components.with_ap2_activity_gated(arousal);
    dt_tuning::string_modes_into(
        StringModeInputs {
            lambda: snd.tuning.tone_diamond().controls().lambda,
            period_cents: snd.tuning.period_cents,
            generator_cents: snd.tuning.generator_cents,
            prime_limit: snd.tuning.prime_limit,
            pluck_position: snd.exciter.pluck.position,
            pluck_size: snd.exciter.pluck.size,
            brightness: snd.resonator.brightness,
            arousal: Some(ArousalPlacement {
                parameters: snd.expression.arousal.placement_parameters(),
                arousal,
                richness: arousal_components.richness,
                doppelganger: arousal_components.doppelganger,
                brightness_offset: arousal_components.brightness_offset,
                retained_energy: retained_energy_fraction(arousal_components.retained_energy),
                host_shimmer_activity: arousal_components.host_shimmer_activity,
                dop_shimmer_activity: arousal_components.dop_shimmer_activity,
                dop_jitter_activity: arousal_components.dop_jitter_activity,
            }),
            material: snd.resonator.material,
            decay: snd.resonator.decay,
            n_period: &temp.partials.n_period,
            n_generator: &temp.partials.n_generator,
        },
        f0_hz,
        max_partials,
        sr_hz,
        scratch,
        out,
    )
}

/// Body resonances as absolute-Hz modes carrying rate (the CNMAT body model is already Hz/rate).
/// Order matches 2032's `coll BodyModels → resonators~`: **source order, no sort, no slice** —
/// the global body bank holds up to `MAX_BODY` = 64 ≥ the ≤30 stored modes, so nothing is
/// dropped for capacity. Only `freq ≤ 0` padding is filtered (a 0 Hz resonator is silent
/// anyway). The modes are never sorted by gain or cut to a count.
pub fn body_modes(body: &Body) -> Vec<ResonatorMode> {
    body.modes
        .iter()
        .filter(|m| m[0] > 0.0)
        .map(|m| ResonatorMode {
            freq_hz: m[0],
            gain: m[1],
            rate_hz: m[2].max(1.0e-3),
            osc_amp: 0.0,
            ..ResonatorMode::silent()
        })
        .collect()
}

// --- polyphonic engine -----------------------------------------------------

/// Normalize a temperament name for lookup: ASCII-lowercase and drop `-`/`_`, so the preset
/// field `dbl_meantone` matches the file `dbl-meantone.temperament.json` (and `Syntonic`
/// matches `syntonic`).
fn norm_temp_name(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '-' && *c != '_')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// True if `name` normalizes (see [`norm_temp_name`]) to the already-
/// normalized `key` — compared char by char, with no allocation, so the live
/// engine paths can resolve a preset's temperament on the audio thread.
fn norm_temp_eq(name: &str, key: &str) -> bool {
    let mut a = name
        .chars()
        .filter(|c| *c != '-' && *c != '_')
        .map(|c| c.to_ascii_lowercase());
    let mut b = key.chars();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => continue,
            _ => return false,
        }
    }
}

/// Allocation-free lookup of a normalized-name-keyed library map.
fn find_norm<'a, V>(map: &'a HashMap<String, V>, name: &str) -> Option<&'a V> {
    map.iter()
        .find(|(key, _)| norm_temp_eq(name, key))
        .map(|(_, v)| v)
}

/// The body name with which a MeloPresto Sound states that it has no body.
fn states_no_body(model: &str) -> bool {
    model == "(none)"
}

/// Refuse a MeloPresto Sound that names a temperament or a body the library
/// lacks (owner decision 2026-11-19): the temperament first, then the body.
/// The names are matched exactly as the lookups that use them match:
/// the temperament through [`find_norm`], the body by its exact name; a
/// sound whose body is `(none)` states that it has no body and is not
/// refused for it. `at` is prefixed to the refusal's `path` to say which
/// sound: empty for the one sound handed in, `sounds[i].` for a library's
/// sound at position `i`. Asks for memory only to refuse, so the audio
/// thread may call it (`RT-001`).
fn refuse_names_the_library_lacks(
    temps: &HashMap<String, Temperament>,
    bodies: &HashMap<String, Body>,
    snd: &MeloSound,
    at: &str,
    live_sound: bool,
) -> Result<()> {
    if find_norm(temps, &snd.tuning.temperament).is_none() {
        return Err(MeloSoundError::UnknownTemperament {
            path: format!("{at}tuning.temperament"),
            name: snd.tuning.temperament.clone(),
            live_sound,
        });
    }
    if !states_no_body(&snd.body.model) && !bodies.contains_key(&snd.body.model) {
        return Err(MeloSoundError::UnknownBody {
            path: format!("{at}body.model"),
            name: snd.body.model.clone(),
            live_sound,
        });
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EngineVoiceKey {
    Hz(u32),
    Dtf0(u16),
    /// A voice the caller addresses by its own 32-bit id. The engine never
    /// interprets the value.
    Host(u32),
}

impl EngineVoiceKey {
    /// Opaque voice id handed to the format-blind [`ModalCore`], which never
    /// interprets it. The two top bits tag the key kind so `Dtf0(note)` ids
    /// (small, tag 00), `Hz(bits)` ids (tag 10) and `Host(id)` ids (tag 01)
    /// never collide.
    fn vid(self) -> u64 {
        match self {
            EngineVoiceKey::Hz(bits) => (1u64 << 63) | bits as u64,
            EngineVoiceKey::Dtf0(note) => note as u64,
            EngineVoiceKey::Host(id) => (1u64 << 62) | id as u64,
        }
    }
}

/// True if a `vid` came from a `Dtf0(note)` key (both tag bits clear).
fn vid_is_dtf0(id: u64) -> bool {
    id >> 62 == 0
}

fn vid_dtf0_note(id: u64) -> u16 {
    id as u16
}

/// True if a `vid` came from a `Host(id)` key (tag 01).
fn vid_is_host(id: u64) -> bool {
    id >> 62 == 1
}

fn vid_host_id(id: u64) -> u32 {
    id as u32
}

/// 2032 `p Body` crossfade gains from BodyXFade (0..100) — traced in `2032.mxf`'s `p Body`:
/// the BodyXFade inlet fans to `* 0.28` (body path, **raw** BodyXFade) and `scale 0. 100. 1. 0.`
/// (direct path). So `direct = 1 − BodyXFade/100` and `body = BodyXFade · 0.28` (raw — body gain
/// ranges 0..28, **not** `/100`). Output = dry·direct + resonators(dry)·body.
fn body_xfade_gains(xfade: f32) -> (f32, f32) {
    (1.0 - xfade / 100.0, xfade * 0.28)
}

fn arousal_component_parameter(id: &str) -> Option<&'static LiveParameter> {
    LIVE_PARAMETERS
        .iter()
        .find(|parameter| parameter.id == id && id.starts_with("expression_axis.arousal."))
}

/// A number parameter's setter and, where the parameter can be read back, its
/// getter.
type NumberParameterSetter = fn(&mut ModalEngine, f32) -> Result<()>;
type NumberParameterGetter = fn(&ModalEngine) -> Result<f32>;

/// Every number parameter of [`ModalEngine`] that a caller sets by its
/// identifier, with one spelling each: the identifier of its live parameter
/// or expression control. The Arousal components are read from
/// [`LIVE_PARAMETERS`] (`expression_axis.arousal.*`) and are not listed here.
/// The dynamics control has a setter and no getter.
const NUMBER_PARAMETERS: &[(&str, NumberParameterSetter, Option<NumberParameterGetter>)] = &[
    (RESONATOR_BRIGHTNESS.id, ModalEngine::set_brightness, Some(ModalEngine::brightness)),
    (AROUSAL_CONTROL.id, ModalEngine::set_arousal, Some(ModalEngine::arousal)),
    (RESONATOR_MATERIAL.id, ModalEngine::set_material, Some(ModalEngine::material)),
    (RESONATOR_DECAY.id, ModalEngine::set_decay, Some(ModalEngine::decay)),
    (RESONATOR_NOTE_OFF_DECAY.id, ModalEngine::set_note_off_decay, Some(ModalEngine::note_off_decay)),
    (EXCITER_PLUCK_POSITION.id, ModalEngine::set_pluck_position, Some(ModalEngine::pluck_position)),
    (EXCITER_PLUCK_SIZE.id, ModalEngine::set_pluck_size, Some(ModalEngine::pluck_size)),
    (EXCITER_IMPACT_HARDNESS.id, ModalEngine::set_impact_hardness, Some(ModalEngine::impact_hardness)),
    (EXCITER_CONTINUOUS_FADE.id, ModalEngine::set_continuous_fade, Some(ModalEngine::continuous_fade)),
    (EXCITER_CONTINUOUS_PITCH.id, ModalEngine::set_continuous_pitch, Some(ModalEngine::continuous_pitch)),
    (EXCITER_CONTINUOUS_Q.id, ModalEngine::set_continuous_q, Some(ModalEngine::continuous_q)),
    (EXCITER_MIC_GAIN.id, ModalEngine::set_mic_gain, Some(ModalEngine::mic_gain)),
    (EXCITER_BOW_ATTACK_MS.id, ModalEngine::set_bow_attack_ms, Some(ModalEngine::bow_attack_ms)),
    (EXCITER_BOW_DECAY_MS.id, ModalEngine::set_bow_decay_ms, Some(ModalEngine::bow_decay_ms)),
    (EXCITER_BOW_SUSTAIN.id, ModalEngine::set_bow_sustain, Some(ModalEngine::bow_sustain)),
    (EXCITER_BOW_RELEASE_MS.id, ModalEngine::set_bow_release_ms, Some(ModalEngine::bow_release_ms)),
    (EXCITER_NOISE_ATTACK_MS.id, ModalEngine::set_noise_attack_ms, Some(ModalEngine::noise_attack_ms)),
    (EXCITER_NOISE_DECAY_MS.id, ModalEngine::set_noise_decay_ms, Some(ModalEngine::noise_decay_ms)),
    (EXCITER_NOISE_SUSTAIN.id, ModalEngine::set_noise_sustain, Some(ModalEngine::noise_sustain)),
    (EXCITER_NOISE_RELEASE_MS.id, ModalEngine::set_noise_release_ms, Some(ModalEngine::noise_release_ms)),
    (BODY_XFADE.id, ModalEngine::set_body_xfade, Some(ModalEngine::body_xfade)),
    (REVERB_MIX.id, ModalEngine::set_reverb_mix, Some(ModalEngine::reverb_mix)),
    (REVERB_ROOM_SIZE.id, ModalEngine::set_reverb_room_size, Some(ModalEngine::reverb_room_size)),
    (REVERB_DAMPING.id, ModalEngine::set_reverb_damping, Some(ModalEngine::reverb_damping)),
    (GLOBAL_VOLUME.id, ModalEngine::set_output_volume, Some(ModalEngine::output_volume)),
    (DYNAMICS_CONTROL.id, ModalEngine::set_dynamics_macro, None),
    (VIBRATO_INTENSITY_CONTROL.id, ModalEngine::set_motion_vibrato_intensity, Some(|engine| Ok(engine.motion_vibrato_intensity()))),
    (TREMOLO_INTENSITY_CONTROL.id, ModalEngine::set_tremolo_intensity, Some(|engine| Ok(engine.tremolo_intensity()))),
    (BLUE_AXIS.id, ModalEngine::set_blue_axis, Some(ModalEngine::blue_axis)),
    (VIBRATO_AMOUNT.id, ModalEngine::set_vibrato_amount, Some(ModalEngine::vibrato_amount)),
    (VIBRATO_ATTACK.id, ModalEngine::set_vibrato_attack, Some(ModalEngine::vibrato_attack)),
    (VIBRATO_SPEED.id, ModalEngine::set_vibrato_speed, Some(ModalEngine::vibrato_speed)),
    (TUNING_GENERATOR_CENTS.id, ModalEngine::set_tuning_generator_cents, Some(ModalEngine::tuning_generator_cents)),
    (TUNING_PERIOD_CENTS.id, ModalEngine::set_tuning_period_cents, Some(ModalEngine::tuning_period_cents)),
    (TUNING_REFERENCE_TONE.id, ModalEngine::set_tuning_reference_tone, Some(ModalEngine::tuning_reference_tone)),
    (TUNING_PRIME_LIMIT.id, ModalEngine::set_prime_limit, Some(ModalEngine::prime_limit)),
    (TONE_DIAMOND_X.id, ModalEngine::set_tone_diamond_x, Some(ModalEngine::tone_diamond_x)),
    (TONE_DIAMOND_Y.id, ModalEngine::set_tone_diamond_y, Some(ModalEngine::tone_diamond_y)),
];

fn live_param_in(value: f32, parameter: &LiveParameter) -> Result<f32> {
    live_param(value, parameter.min, parameter.max, parameter.id)
}

/// A single live control's value, refused when it is not finite or lies
/// outside `min..=max` (the limits themselves are accepted). The refusal
/// asks for no memory, so a setter may run on the audio thread (`RT-001`);
/// each caller limits its own control before it calls (owner decision
/// 2026-11-19).
fn live_param(value: f32, min: f32, max: f32, path: &'static str) -> Result<f32> {
    if !value.is_finite() {
        return Err(MeloSoundError::NotFinite { path });
    }
    if value < min || value > max {
        return Err(MeloSoundError::LiveParameterOutOfRange { path, value, min, max });
    }
    Ok(value)
}

/// The frequency at which the component sounds the 2032 note `note`: the
/// DTf0 fundamental under `tuning`, with the Blue Axis offset for the note's
/// generator count `k` on top. The offset is keyed by the voice's lattice
/// generator coordinate from the DTf0 decode; the returned `trace` stays the
/// faithful 2032 DTf0 trace, the note's pitch without the Blue Axis bend.
/// Note-on and the retuning of held notes call this to set the voice's
/// frequency; [`ModalEngine::note_frequency`] states the note's pitch from
/// `dtf0_frequency` alone. It asks for no memory.
fn dtf0_sounding(
    note: u16,
    tuning: &DtTuning,
    ji_map: &Dtf0JiMap,
    blue_axis_eval: &BlueAxisEvaluator,
    blue_axis: f32,
) -> std::result::Result<Dtf0SoundingOutput, Dtf0NoteOutsideTable> {
    let trace = dtf0_frequency(note, tuning, ji_map)?;
    let f0_hz = ModalEngine::apply_cents_offset_hz(
        trace.f0_hz,
        blue_axis_delta_for_voice(blue_axis_eval, blue_axis, i32::from(trace.k)),
    );
    Ok(Dtf0SoundingOutput { trace, f0_hz })
}

/// The 2032 note through which the component starts the note at lattice
/// position `(n_per, n_gen)`. For each generator count it holds, the 2032 note
/// table holds one unbroken run of period counts, so a position the table
/// does not hold is refused with the range of generator counts the table
/// holds (`name` is `n_gen`) or the run of period counts it holds for `n_gen`
/// (`name` is `n_per`). Asks for no memory.
fn dtf0_note_at(n_per: i32, n_gen: i32) -> Result<u16> {
    if let (Ok(j), Ok(k)) = (i16::try_from(n_per), i16::try_from(n_gen)) {
        if let Some(note) = dtf0_note_for_jk_2032(j, k) {
            return Ok(note);
        }
    }
    let (mut gen_min, mut gen_max) = (i32::MAX, i32::MIN);
    let (mut per_min, mut per_max) = (i32::MAX, i32::MIN);
    let mut note = 0_u16;
    while let Some((j, k)) = dtf0_jk_pair_2032(note) {
        let (j, k) = (i32::from(j), i32::from(k));
        gen_min = gen_min.min(k);
        gen_max = gen_max.max(k);
        if k == n_gen {
            per_min = per_min.min(j);
            per_max = per_max.max(j);
        }
        note += 1;
    }
    Err(if per_min > per_max {
        MeloSoundError::LatticeOutOfRange { name: "n_gen", value: n_gen, min: gen_min, max: gen_max }
    } else {
        MeloSoundError::LatticeOutOfRange { name: "n_per", value: n_per, min: per_min, max: per_max }
    })
}

/// The one Blue Axis deviation authority for voices: generator coordinate `k`
/// (from the DTf0 decode) plus the current axis position → cents. Exactly
/// `0.0` at center, for every unmapped class, and for jkArray coordinates
/// outside the mapped `i8` span.
fn blue_axis_delta_for_voice(eval: &BlueAxisEvaluator, t: f32, k: i32) -> f64 {
    if t == 0.0 || !(i32::from(i8::MIN)..=i32::from(i8::MAX)).contains(&k) {
        return 0.0;
    }
    eval.delta_cents(k as i8, t as f64)
}

#[derive(Debug, Clone, Copy)]
struct DynamicsMacroBase {
    master: f32,
    volume: f32,
    brightness: f32,
    decay: f32,
}

#[derive(Debug, Clone, Copy)]
struct ArousalBase {
    master: f32,
    brightness: f32,
    decay: f32,
}

#[derive(Debug, Clone, Copy)]
struct ArousalComponentControls {
    richness: f32,
    doppelganger: f32,
    brightness_offset: f32,
    resonator_brightness: f32,
    resonator_decay: f32,
    master_gain: f32,
    retained_energy: f32,
    host_shimmer_activity: f32,
    dop_shimmer_activity: f32,
    dop_jitter_activity: f32,
}

impl Default for ArousalComponentControls {
    fn default() -> Self {
        Self::neutral()
    }
}

impl ArousalComponentControls {
    fn neutral() -> Self {
        Self {
            richness: AROUSAL_RICHNESS.start_value(),
            doppelganger: AROUSAL_DOPPELGANGER.start_value(),
            brightness_offset: AROUSAL_BRIGHTNESS_OFFSET.start_value(),
            resonator_brightness: AROUSAL_RESONATOR_BRIGHTNESS.start_value(),
            resonator_decay: AROUSAL_RESONATOR_DECAY.start_value(),
            master_gain: AROUSAL_MASTER_GAIN.start_value(),
            retained_energy: 0.0,
            host_shimmer_activity: AROUSAL_HOST_SHIMMER_ACTIVITY.start_value(),
            dop_shimmer_activity: AROUSAL_DOP_SHIMMER_ACTIVITY.start_value(),
            dop_jitter_activity: AROUSAL_DOP_JITTER_ACTIVITY.start_value(),
        }
    }

}

impl ArousalComponentControls {
    fn any_active(self) -> bool {
        self.richness.abs() > 0.001
            || self.doppelganger.abs() > 0.001
            || self.brightness_offset.abs() > 0.001
            || self.resonator_brightness.abs() > 0.001
            || self.resonator_decay.abs() > 0.001
            || self.master_gain.abs() > 0.001
            || self.host_shimmer_activity.abs() > 0.001
            || self.dop_shimmer_activity.abs() > 0.001
            || self.dop_jitter_activity.abs() > 0.001
    }

    fn with_ap2_activity_gated(self, arousal: Option<f32>) -> Self {
        if arousal.unwrap_or(0.0) > 0.0 {
            return self;
        }
        Self {
            host_shimmer_activity: 0.0,
            dop_shimmer_activity: 0.0,
            dop_jitter_activity: 0.0,
            ..self
        }
    }
}

fn retained_energy_fraction(axis: f32) -> f32 {
    (-axis).clamp(0.0, 1.0)
}

fn base_arousal_effective_axis(axis: f32, negative_scale: f32) -> f32 {
    if axis < 0.0 {
        axis * negative_scale
    } else {
        axis
    }
}

fn is_ap2_activity_component(id: &str) -> bool {
    matches!(
        id,
        "expression_axis.arousal.host_shimmer_activity"
            | "expression_axis.arousal.dop_shimmer_activity"
            | "expression_axis.arousal.dop_jitter_activity"
    )
}

/// The code a `Tuning` stores for a prime limit: 5, 7 and 11 are 0, 1 and 2.
/// `None` for any other limit.
pub fn prime_limit_code(prime_limit: u8) -> Option<i32> {
    match prime_limit {
        5 => Some(0),
        7 => Some(1),
        11 => Some(2),
        _ => None,
    }
}

/// The prime-limit codes as a sentence ends them: `0, 1, or 2`.
fn prime_limit_codes_text() -> String {
    let (min, max) = (TUNING_PRIME_LIMIT.min as i32, TUNING_PRIME_LIMIT.max as i32);
    let codes: Vec<String> = (min..=max).map(|code| code.to_string()).collect();
    match codes.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{}, or {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

fn prime_limit_index(value: f32) -> Result<i32> {
    if !value.is_finite() {
        return Err(MeloSoundError::NotFinite { path: TUNING_PRIME_LIMIT.id });
    }
    let rounded = value.round();
    if (value - rounded).abs() > 1.0e-6 || !(TUNING_PRIME_LIMIT.min..=TUNING_PRIME_LIMIT.max).contains(&rounded) {
        return Err(MeloSoundError::PrimeLimitOutOfRange {
            path: TUNING_PRIME_LIMIT.id,
            value,
            min: TUNING_PRIME_LIMIT.min,
            max: TUNING_PRIME_LIMIT.max,
        });
    }
    Ok(rounded as i32)
}

/// The exciter modes, each in its one spelling; a mode's code is its
/// position (`exciter.type_id`).
const EXCITER_MODE_NAMES: [&str; 3] = ["impact", "continuous", "mic"];

fn exciter_mode_id(mode: &str) -> Result<(&'static str, f32)> {
    match EXCITER_MODE_NAMES.iter().position(|name| *name == mode) {
        Some(code) => Ok((EXCITER_MODE_NAMES[code], code as f32)),
        None => Err(MeloSoundError::UnknownExciterMode { text: mode.to_string() }),
    }
}

/// A 2032 note as note-on starts it: `trace` is the note's DTf0 decode, its
/// pitch without the Blue Axis bend; `f0_hz` is the frequency the voice is
/// started at, the Blue Axis offset included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dtf0SoundingOutput {
    pub trace: Dtf0Output,
    pub f0_hz: f64,
}

/// A host voice's optional MeloPresto lattice identity `(nPer, nGen)` — the note's
/// position on the period/generator lattice with Re = `(0, 0)`, exactly the
/// MeloPresto Staff convention (`note_sounding_pitch`) and the Blue Axis class key.
/// Lattice metadata lives here, above `dt-sound`, never in the render core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostVoiceLattice {
    pub n_per: i32,
    pub n_gen: i32,
}

/// Why a host-voice operation was refused. Every variant is a plain value so
/// the real-time caller can report it without allocating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostVoiceError {
    /// No MeloPresto Sound instrument is loaded.
    NoInstrument,
    /// A voice with this id is already active (held or releasing).
    DuplicateActive(u32),
    /// No active voice carries this id.
    NotFound(u32),
    /// The base frequency was not a positive finite number.
    InvalidFrequency,
    /// The velocity was not finite.
    InvalidVelocity,
    /// The tuning offset (cents) was not finite.
    InvalidCents,
    /// The lattice coordinate `nGen` is outside the MeloPresto scope
    /// (`melo-note-class` `MIN_NGEN..=MAX_NGEN`).
    LatticeOutOfScope,
}

/// How [`ModalEngine::host_voice_start`] found room: a free slot, or a
/// deterministic steal (an already-releasing voice first, else the oldest).
/// The payload is the stolen voice's host id when the stolen voice was a host
/// voice (`None` when a voice started by frequency or by 2032 note number
/// made room).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostVoiceStart {
    Started,
    StoleReleasing(Option<u32>),
    StoleOldest(Option<u32>),
}

/// A snapshot of one host voice's engine-side metadata (query surface).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostVoiceInfo {
    pub id: u32,
    /// The host-supplied base frequency (before lattice/axis/expression).
    pub base_hz: f32,
    /// The frequency the voice currently sounds at (after the Blue Axis, the
    /// live lattice tuning delta and the per-note tuning expression).
    pub sounding_hz: f32,
    pub lattice: Option<HostVoiceLattice>,
    /// The per-note tuning expression currently applied, in cents.
    pub expression_cents: f32,
    pub releasing: bool,
    /// Monotonic start ordinal (older voices have smaller ages).
    pub age: u64,
}

#[derive(Debug, Clone, Copy)]
struct HostVoiceSlot {
    active: bool,
    id: u32,
    base_hz: f32,
    expression_cents: f32,
    lattice: Option<HostVoiceLattice>,
    age: u64,
}

impl HostVoiceSlot {
    const EMPTY: Self = Self {
        active: false,
        id: 0,
        base_hz: 0.0,
        expression_cents: 0.0,
        lattice: None,
        age: 0,
    };
}

/// The Kernel's sound-production component: per-note string voices summed, then a
/// GLOBAL body bank, a STEREO `freeverb~`, and dry/wet scaled by Volume. Master = 1.0 (each
/// preset's own Volume sets relative loudness; soft-clip is a DAC safety, not in 2032).
pub struct ModalEngine {
    temps: HashMap<String, Temperament>,
    /// The keys of `temps` in the order the library lists the temperaments.
    temp_order: Vec<String>,
    ji_maps: HashMap<String, Dtf0JiMap>,
    bodies: HashMap<String, Body>,
    sounds: HashMap<String, MeloSound>,
    order: Vec<String>,
    current: String,
    live_sound: Option<MeloSound>,
    mic_gain: f32,
    master_gain: f32,
    dynamics_macro: f32,
    dynamics_macro_base: Option<DynamicsMacroBase>,
    arousal: f32,
    arousal_components: ArousalComponentControls,
    /// True once the player sets the retained-energy component; until then it
    /// follows each adopted sound's stated start value.
    retained_energy_set_by_player: bool,
    arousal_base: Option<ArousalBase>,
    /// The vibrato and tremolo intensity controls' values; the depths and
    /// rates below are derived from them with the current sound's numbers.
    motion_vibrato_intensity: f32,
    tremolo_intensity: f32,
    motion_vibrato_amount: f32,
    motion_vibrato_speed_hz: f32,
    tremolo_depth: f32,
    tremolo_speed_hz: f32,
    /// Blue Axis position `t` (dimensionless axis-units in [-1, +1]; 0 = the
    /// tempered rest, a bit-exact no-op). Last-write-wins live control state.
    blue_axis: f32,
    /// Precomputed per-class Blue Axis functions for the blues dataset.
    blue_axis_eval: BlueAxisEvaluator<'static>,
    /// The format-blind render core: live voices + global body bank + reverb,
    /// fed already-placed Hz modes. Owns sr/master/voice state.
    core: ModalCore,
    /// Preallocated placement scratch + output so note-on/retune never allocate.
    mode_scratch: StringModeScratch,
    modes_out: Vec<ResonatorMode>,
    /// Host-addressed voice metadata (fixed capacity = the core's voice bank).
    host_voices: [HostVoiceSlot; MAX_VOICES],
    host_voice_age: u64,
    /// The selected MeloPresto Sound's authored `(generator, period)` cents — the
    /// neutral point of the live tuning delta applied to lattice voices.
    host_tuning_origin: (f32, f32),
}

impl ModalEngine {
    /// Build the component from a library. Refuses the library when any of
    /// its sounds names a temperament or a body the library lacks, naming
    /// the first such sound by its position in `sounds_vec` (see
    /// [`MeloSoundError::UnknownTemperament`]).
    pub fn from_parts(
        temperaments: Vec<Temperament>,
        bodies_vec: Vec<Body>,
        sounds_vec: Vec<MeloSound>,
    ) -> Result<Self> {
        let ji_maps = temperaments
            .iter()
            .map(|temp| Ok((norm_temp_name(&temp.name), temp.ji_map()?)))
            .collect::<Result<HashMap<String, Dtf0JiMap>>>()?;
        let temp_order = temperaments.iter().map(|temp| norm_temp_name(&temp.name)).collect();
        let temps = temperaments
            .into_iter()
            .map(|temp| (norm_temp_name(&temp.name), temp))
            .collect();
        let bodies = bodies_vec
            .into_iter()
            .map(|body| (body.name.clone(), body))
            .collect();
        for (index, sound) in sounds_vec.iter().enumerate() {
            refuse_names_the_library_lacks(&temps, &bodies, sound, &format!("sounds[{index}]."), false)?;
        }
        let mut sounds = HashMap::new();
        let mut order = Vec::new();
        for sound in sounds_vec {
            order.push(sound.meta.name.clone());
            sounds.insert(sound.meta.name.clone(), sound);
        }
        order.sort();
        let current = order.first().cloned().unwrap_or_default();
        let live_sound = sounds.get(&current).cloned();

        let mut engine = Self {
            temps,
            temp_order,
            ji_maps,
            bodies,
            sounds,
            order,
            current,
            live_sound,
            mic_gain: EXCITER_MIC_GAIN.start_value(),
            master_gain: 1.0,
            dynamics_macro: DYNAMICS_CONTROL.neutral,
            dynamics_macro_base: None,
            arousal: AROUSAL_CONTROL.neutral,
            arousal_components: ArousalComponentControls::neutral(),
            retained_energy_set_by_player: false,
            arousal_base: None,
            motion_vibrato_intensity: VIBRATO_INTENSITY_CONTROL.neutral,
            tremolo_intensity: TREMOLO_INTENSITY_CONTROL.neutral,
            motion_vibrato_amount: 0.0,
            motion_vibrato_speed_hz: 0.0,
            tremolo_depth: 0.0,
            tremolo_speed_hz: 0.0,
            blue_axis: BLUE_AXIS.start_value(),
            blue_axis_eval: BLUES_BLUE_AXIS,
            core: ModalCore::new(48_000.0),
            mode_scratch: StringModeScratch::with_capacity(MAX_MODES),
            modes_out: Vec::with_capacity(MAX_MODES),
            host_voices: [HostVoiceSlot::EMPTY; MAX_VOICES],
            host_voice_age: 0,
            host_tuning_origin: (0.0, 0.0),
        };
        engine.rebuild_body();
        engine.reset_expression_bases();
        engine.capture_host_tuning_origin();
        Ok(engine)
    }

    /// Remember the selected MeloPresto Sound's authored tuning as the neutral point
    /// for lattice voices (see [`Self::host_voice_sounding_hz`]).
    fn capture_host_tuning_origin(&mut self) {
        self.host_tuning_origin = self
            .current_sound()
            .map(|s| (s.tuning.generator_cents, s.tuning.period_cents))
            .unwrap_or((0.0, 0.0));
    }

    /// Load the current sound's body into the body bank: the body it names,
    /// or none when it states `(none)`. Every path that adopts a sound has
    /// refused one whose body the library lacks, so the lookup finds the
    /// body; a debug build stops if it does not.
    fn rebuild_body(&mut self) {
        let modes = match self.current_sound() {
            Some(snd) if !states_no_body(&snd.body.model) => {
                let body = self.bodies.get(&snd.body.model);
                debug_assert!(body.is_some(), "body {:?} was adopted unrefused", snd.body.model);
                body.map(body_modes).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        self.core.load_body(&modes);
    }

    fn current_sound(&self) -> Option<&MeloSound> {
        self.live_sound
            .as_ref()
            .or_else(|| self.sounds.get(&self.current))
    }

    /// Return the dynamics control and Arousal to the values that change
    /// nothing, forget their captured bases, and take the adopted sound's
    /// expression numbers (`KERN-010`) - the reset every instrument adoption
    /// path performs. No allocation.
    fn reset_expression_bases(&mut self) {
        self.dynamics_macro = DYNAMICS_CONTROL.neutral;
        self.dynamics_macro_base = None;
        self.arousal = AROUSAL_CONTROL.neutral;
        self.arousal_base = None;
        let Some(expression) = self.current_sound().map(|snd| snd.expression) else {
            return;
        };
        if !self.retained_energy_set_by_player {
            self.arousal_components.retained_energy = -expression.arousal.retained_energy;
        }
        self.apply_periodic_intensities(&expression);
    }

    /// Derive the vibrato and tremolo depths and rates the two intensity
    /// controls ask for from a sound's numbers.
    fn apply_periodic_intensities(&mut self, expression: &Expression) {
        let vibrato = expression.vibrato_intensity;
        self.motion_vibrato_amount = vibrato.depth_max * self.motion_vibrato_intensity;
        self.motion_vibrato_speed_hz = vibrato.rate_hz(self.motion_vibrato_intensity);
        let tremolo = expression.tremolo_intensity;
        self.tremolo_depth = tremolo.depth_max * self.tremolo_intensity;
        self.tremolo_speed_hz = tremolo.rate_hz(self.tremolo_intensity);
    }

    fn current_sound_res(&self) -> Result<&MeloSound> {
        self.current_sound()
            .ok_or(MeloSoundError::NoInstrument)
    }

    fn current_sound_mut(&mut self) -> Result<&mut MeloSound> {
        self.live_sound
            .as_mut()
            .ok_or(MeloSoundError::NoInstrument)
    }

    fn dtf0_map_for(&self, snd: &MeloSound) -> Result<&Dtf0JiMap> {
        dtf0_map_for_in(&self.ji_maps, snd)
    }

    fn update_string_voices(&mut self) -> Result<()> {
        let arousal = self.active_arousal();
        let arousal_components = self.arousal_components;
        let Self {
            live_sound,
            sounds,
            current,
            temps,
            core,
            mode_scratch,
            mic_gain,
            motion_vibrato_amount,
            ..
        } = self;
        let snd = match live_sound.as_ref().or_else(|| sounds.get(current.as_str())) {
            Some(snd) => snd,
            None => return Ok(()),
        };
        let temp = temp_for_in(temps, snd)?;
        let params = live_voice_params_for(snd, *mic_gain, *motion_vibrato_amount);
        let sr = core.sr();
        core.retune(&params, |_id, f0, out| {
            string_modes_with_arousal_into(
                snd,
                temp,
                f0,
                MAX_MODES,
                sr,
                arousal,
                arousal_components,
                mode_scratch,
                out,
            );
            Some(f0)
        });
        Ok(())
    }

    fn update_string_voices_with_current_dtf0_map(&mut self) -> Result<()> {
        let arousal = self.active_arousal();
        let arousal_components = self.arousal_components;
        let blue_axis = self.blue_axis;
        let host_tuning_origin = self.host_tuning_origin;
        let Self {
            live_sound,
            sounds,
            current,
            temps,
            ji_maps,
            core,
            mode_scratch,
            mic_gain,
            motion_vibrato_amount,
            blue_axis_eval,
            host_voices,
            ..
        } = self;
        let snd = match live_sound.as_ref().or_else(|| sounds.get(current.as_str())) {
            Some(snd) => snd,
            None => return Ok(()),
        };
        let ji_map = dtf0_map_for_in(ji_maps, snd)?;
        let temp = temp_for_in(temps, snd)?;
        let params = live_voice_params_for(snd, *mic_gain, *motion_vibrato_amount);
        let sr = core.sr();
        let blue_eval = &*blue_axis_eval;
        let host_voices = &*host_voices;
        let mut err: Option<MeloSoundError> = None;
        let dt_tuning = snd.tuning.dt_tuning();
        core.retune(&params, |id, f0, out| {
            if err.is_some() {
                return None;
            }
            // DTf0-keyed voices follow the live tuning edit — including the
            // current Blue Axis deviation for their generator class (`k` from
            // the DTf0 decode); host voices follow their lattice identity
            // (Blue Axis + live tuning delta + expression); Hz voices keep f0.
            let f0 = if vid_is_dtf0(id) {
                let note = vid_dtf0_note(id);
                match dt_tuning
                    .map_err(MeloSoundError::from)
                    .and_then(|tuning| Ok(dtf0_sounding(note, &tuning, ji_map, blue_eval, blue_axis)?))
                {
                    Ok(out) => out.f0_hz as f32,
                    Err(e) => {
                        err = Some(e);
                        return None;
                    }
                }
            } else if vid_is_host(id) {
                match host_voices
                    .iter()
                    .find(|slot| slot.active && slot.id == vid_host_id(id))
                {
                    Some(slot) => host_voice_sounding_hz(
                        slot,
                        blue_eval,
                        blue_axis,
                        &snd.tuning,
                        host_tuning_origin,
                    ),
                    None => f0,
                }
            } else {
                f0
            };
            string_modes_with_arousal_into(
                snd,
                temp,
                f0,
                MAX_MODES,
                sr,
                arousal,
                arousal_components,
                mode_scratch,
                out,
            );
            Some(f0)
        });
        match err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Retune the sounding voices to the current tuning. Every tuning setter
    /// calls it, so a tuning change reaches the held notes for any caller.
    fn refresh_active_dtf0_voices(&mut self) -> Result<()> {
        self.update_string_voices_with_current_dtf0_map()
    }

    /// Set the sample rate the component renders at. A rate that is not
    /// finite or lies outside [`SAMPLE_RATE_MIN_HZ`]`..=`[`SAMPLE_RATE_MAX_HZ`]
    /// is refused, and the refusal carries both limits.
    pub fn set_sample_rate(&mut self, sr: f32) -> Result<()> {
        if !sr.is_finite() || !(SAMPLE_RATE_MIN_HZ..=SAMPLE_RATE_MAX_HZ).contains(&sr) {
            return Err(MeloSoundError::SampleRateOutOfRange {
                value: sr,
                min: SAMPLE_RATE_MIN_HZ,
                max: SAMPLE_RATE_MAX_HZ,
            });
        }
        self.core.set_sample_rate(sr);
        self.rebuild_body();
        Ok(())
    }
    pub fn set_master(&mut self, g: f32) -> Result<()> {
        if !g.is_finite() || g < 0.0 {
            return Err(MeloSoundError::MasterGainInvalid { value: g });
        }
        self.master_gain = g;
        self.dynamics_macro_base = None;
        self.arousal_base = None;
        self.core.set_master(g);
        Ok(())
    }
    pub fn instruments(&self) -> &[String] {
        &self.order
    }
    pub fn current_instrument(&self) -> &str {
        &self.current
    }
    pub fn set_instrument(&mut self, name: &str) -> Result<()> {
        match self.sounds.get(name) {
            Some(sound) => {
                self.current = name.to_string();
                self.live_sound = Some(sound.clone());
                self.reset_expression_bases();
                self.rebuild_body();
                self.capture_host_tuning_origin();
                Ok(())
            }
            None => Err(MeloSoundError::UnknownInstrument { name: name.to_string() }),
        }
    }

    pub fn current_temperament(&self) -> Option<&str> {
        self.current_sound()
            .map(|sound| sound.tuning.temperament.as_str())
    }

    pub fn set_live_melo_sound_json(&mut self, json: &str) -> Result<()> {
        let sound = read_melo_sound_str(json)?;
        if let Err(diagnostics) = validate_melo_sound(&sound) {
            return Err(MeloSoundError::SoundInvalid(diagnostics));
        }
        refuse_names_the_library_lacks(&self.temps, &self.bodies, &sound, "", true)?;
        self.current = sound.meta.name.clone();
        self.live_sound = Some(sound);
        self.reset_expression_bases();
        self.rebuild_body();
        self.capture_host_tuning_origin();
        self.refresh_active_dtf0_voices()
    }

    pub fn body_model(&self) -> Result<String> {
        Ok(self.current_sound_res()?.body.model.clone())
    }

    pub fn set_body_model(&mut self, value: &str) -> Result<()> {
        let value = value.trim();
        if !states_no_body(value) && !self.bodies.contains_key(value) {
            return Err(MeloSoundError::UnknownBody {
                path: "body.model".into(),
                name: value.to_string(),
                live_sound: false,
            });
        }
        let current = self.body_model()?;
        if current == value {
            return Ok(());
        }
        self.current_sound_mut()?.body.model = value.to_string();
        self.rebuild_body();
        Ok(())
    }

    pub fn tuning_snapshot(&self) -> Result<(String, f32, f32, f32, f32, f32, f32)> {
        let tuning = &self.current_sound_res()?.tuning;
        Ok((
            tuning.temperament.clone(),
            tuning.generator_cents,
            tuning.period_cents,
            tuning.reference_tone,
            tuning.prime_limit as f32,
            tuning.tone_diamond.x,
            tuning.tone_diamond.y,
        ))
    }

    /// Apply a current tuning within the engine's already prepared
    /// temperament. Every field changes before a single held-voice refresh;
    /// nothing is allocated unless the tuning is refused. The engine's own
    /// limits are narrower than [`DtTuning`]'s and are checked here.
    pub fn apply_prepared_numeric_tuning(&mut self, prepared: &DtTuning) -> Result<()> {
        let generator_cents = prepared.generator_cents() as f32;
        let period_cents = prepared.period_cents() as f32;
        let reference_tone = prepared.reference_tone_hz() as f32;
        for (value, min, max, name) in [
            (generator_cents, TUNING_GENERATOR_CENTS.min, TUNING_GENERATOR_CENTS.max, "generator"),
            (period_cents, TUNING_PERIOD_CENTS.min, TUNING_PERIOD_CENTS.max, "period"),
            (reference_tone, TUNING_REFERENCE_TONE.min, TUNING_REFERENCE_TONE.max, "reference"),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(MeloSoundError::PreparedOutOfRange { name, value, min, max });
            }
        }
        let tuning = &mut self.current_sound_mut()?.tuning;
        tuning.generator_cents = generator_cents;
        tuning.period_cents = period_cents;
        tuning.reference_tone = reference_tone;
        tuning.tone_diamond = ToneDiamond {
            x: prepared.tone_diamond_x(),
            y: prepared.tone_diamond_y(),
        };
        self.refresh_active_dtf0_voices()
    }

    pub fn set_tuning_snapshot(
        &mut self,
        temperament: &str,
        generator_cents: f32,
        period_cents: f32,
        reference_tone: f32,
        prime_limit: f32,
        tone_diamond_x: f32,
        tone_diamond_y: f32,
    ) -> Result<()> {
        // Every number is checked before anything is set, so a refused
        // snapshot changes nothing, as a refused single control changes
        // nothing.
        if !self.temps.contains_key(&norm_temp_name(temperament)) {
            return Err(MeloSoundError::UnknownTemperament {
                path: "tuning.temperament".into(),
                name: temperament.to_string(),
                live_sound: false,
            });
        }
        live_param_in(generator_cents, &TUNING_GENERATOR_CENTS)?;
        live_param_in(period_cents, &TUNING_PERIOD_CENTS)?;
        live_param_in(reference_tone, &TUNING_REFERENCE_TONE)?;
        prime_limit_index(prime_limit)?;
        tone_diamond_point(tone_diamond_x, tone_diamond_y)?;
        self.set_tuning_temperament(temperament)?;
        self.set_tuning_generator_cents(generator_cents)?;
        self.set_tuning_period_cents(period_cents)?;
        self.set_tuning_reference_tone(reference_tone)?;
        self.set_prime_limit(prime_limit)?;
        self.set_tone_diamond(tone_diamond_x, tone_diamond_y)
    }

    pub fn brightness(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .resonator
            .brightness)
    }

    pub fn set_brightness(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &RESONATOR_BRIGHTNESS)?;
        self.dynamics_macro_base = None;
        self.arousal_base = None;
        self.current_sound_mut()?.resonator.brightness = value;
        self.update_string_voices()
    }

    pub fn material(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.resonator.material)
    }

    pub fn set_material(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &RESONATOR_MATERIAL)?;
        self.current_sound_mut()?.resonator.material = value;
        self.update_string_voices()
    }

    pub fn decay(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.resonator.decay)
    }

    pub fn set_decay(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &RESONATOR_DECAY)?;
        self.dynamics_macro_base = None;
        self.arousal_base = None;
        self.current_sound_mut()?.resonator.decay = value;
        self.update_string_voices()
    }

    pub fn note_off_decay(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .resonator
            .note_off_decay)
    }

    pub fn set_note_off_decay(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &RESONATOR_NOTE_OFF_DECAY)?;
        self.current_sound_mut()?.resonator.note_off_decay = value;
        self.update_string_voices()
    }

    pub fn pluck_position(&self) -> Result<f32> {
        Ok(effective_pluck_position_percent(
            self.current_sound_res()?.exciter.pluck.position,
        ))
    }

    pub fn set_pluck_position(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_PLUCK_POSITION)?;
        self.current_sound_mut()?.exciter.pluck.position = value;
        self.update_string_voices()
    }

    pub fn pluck_size(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .pluck
            .size)
    }

    pub fn set_pluck_size(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_PLUCK_SIZE)?;
        self.current_sound_mut()?.exciter.pluck.size = value;
        self.update_string_voices()
    }

    pub fn exciter_mode(&self) -> Result<String> {
        Ok(self.current_sound_res()?.exciter_mode().to_string())
    }

    pub fn set_exciter_mode(&mut self, value: &str) -> Result<()> {
        let (name, type_id) = exciter_mode_id(value)?;
        let exciter = &mut self.current_sound_mut()?.exciter;
        exciter.type_name = name.to_string();
        exciter.type_id = type_id;
        Ok(())
    }

    pub fn impact_hardness(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .impact
            .hardness)
    }

    pub fn set_impact_hardness(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_IMPACT_HARDNESS)?;
        self.current_sound_mut()?.exciter.impact.hardness = value;
        Ok(())
    }

    pub fn continuous_fade(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .continuous
            .fade)
    }

    pub fn set_continuous_fade(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_CONTINUOUS_FADE)?;
        self.current_sound_mut()?.exciter.continuous.fade = value;
        self.update_string_voices()
    }

    pub fn continuous_pitch(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .continuous
            .pitch)
    }

    pub fn set_continuous_pitch(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_CONTINUOUS_PITCH)?;
        self.current_sound_mut()?.exciter.continuous.pitch = value;
        self.update_string_voices()
    }

    pub fn continuous_q(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .continuous
            .q)
    }

    pub fn set_continuous_q(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_CONTINUOUS_Q)?;
        self.current_sound_mut()?.exciter.continuous.q = value;
        self.update_string_voices()
    }

    pub fn bow_attack_ms(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.exciter.bow.attack)
    }

    pub fn set_bow_attack_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_BOW_ATTACK_MS)?;
        self.current_sound_mut()?.exciter.bow.attack = value;
        self.update_string_voices()
    }

    pub fn bow_decay_ms(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.exciter.bow.decay)
    }

    pub fn set_bow_decay_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_BOW_DECAY_MS)?;
        self.current_sound_mut()?.exciter.bow.decay = value;
        self.update_string_voices()
    }

    pub fn bow_sustain(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .bow
            .sustain)
    }

    pub fn set_bow_sustain(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_BOW_SUSTAIN)?;
        self.current_sound_mut()?.exciter.bow.sustain = value;
        self.update_string_voices()
    }

    pub fn bow_release_ms(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .bow
            .release)
    }

    pub fn set_bow_release_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_BOW_RELEASE_MS)?;
        self.current_sound_mut()?.exciter.bow.release = value;
        self.update_string_voices()
    }

    pub fn noise_attack_ms(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .noise
            .attack)
    }

    pub fn set_noise_attack_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_NOISE_ATTACK_MS)?;
        self.current_sound_mut()?.exciter.noise.attack = value;
        self.update_string_voices()
    }

    pub fn noise_decay_ms(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .noise
            .decay)
    }

    pub fn set_noise_decay_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_NOISE_DECAY_MS)?;
        self.current_sound_mut()?.exciter.noise.decay = value;
        self.update_string_voices()
    }

    pub fn noise_sustain(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .noise
            .sustain)
    }

    pub fn set_noise_sustain(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_NOISE_SUSTAIN)?;
        self.current_sound_mut()?.exciter.noise.sustain = value;
        self.update_string_voices()
    }

    pub fn noise_release_ms(&self) -> Result<f32> {
        Ok(self
            .current_sound_res()?
            .exciter
            .noise
            .release)
    }

    pub fn set_noise_release_ms(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &EXCITER_NOISE_RELEASE_MS)?;
        self.current_sound_mut()?.exciter.noise.release = value;
        self.update_string_voices()
    }

    pub fn mic_gain(&self) -> Result<f32> {
        Ok(self.mic_gain)
    }

    pub fn set_mic_gain(&mut self, value: f32) -> Result<()> {
        self.mic_gain = live_param_in(value, &EXCITER_MIC_GAIN)?;
        self.update_string_voices()
    }

    pub fn body_xfade(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.body.xfade)
    }

    pub fn set_body_xfade(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &BODY_XFADE)?;
        self.current_sound_mut()?.body.xfade = value;
        Ok(())
    }

    pub fn reverb_mix(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.reverb.mix)
    }

    pub fn set_reverb_mix(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &REVERB_MIX)?;
        self.current_sound_mut()?.fx.reverb.mix = value;
        Ok(())
    }

    pub fn reverb_room_size(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.reverb.room_size)
    }

    pub fn set_reverb_room_size(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &REVERB_ROOM_SIZE)?;
        self.current_sound_mut()?.fx.reverb.room_size = value;
        Ok(())
    }

    pub fn reverb_damping(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.reverb.damping)
    }

    pub fn set_reverb_damping(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &REVERB_DAMPING)?;
        self.current_sound_mut()?.fx.reverb.damping = value;
        Ok(())
    }

    pub fn output_volume(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.global.volume)
    }

    pub fn set_output_volume(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &GLOBAL_VOLUME)?;
        self.dynamics_macro_base = None;
        self.current_sound_mut()?.global.volume = value;
        Ok(())
    }

    pub fn arousal(&self) -> Result<f32> {
        Ok(self.arousal)
    }

    pub fn set_arousal(&mut self, value: f32) -> Result<()> {
        let value = live_param(value, AROUSAL_CONTROL.min, AROUSAL_CONTROL.max, AROUSAL_CONTROL.id)?;
        if (self.arousal - value).abs() < 0.001 {
            return Ok(());
        }
        self.arousal = value;
        self.apply_arousal_expression()
    }

    pub fn arousal_component(&self, id: &str) -> Result<f32> {
        match id {
            "expression_axis.arousal.richness" => Ok(self.arousal_components.richness),
            "expression_axis.arousal.doppelganger" => Ok(self.arousal_components.doppelganger),
            "expression_axis.arousal.brightness_offset" => {
                Ok(self.arousal_components.brightness_offset)
            }
            "expression_axis.arousal.resonator_brightness" => {
                Ok(self.arousal_components.resonator_brightness)
            }
            "expression_axis.arousal.resonator_decay" => {
                Ok(self.arousal_components.resonator_decay)
            }
            "expression_axis.arousal.master_gain" => Ok(self.arousal_components.master_gain),
            "expression_axis.arousal.retained_energy" => {
                Ok(self.arousal_components.retained_energy)
            }
            "expression_axis.arousal.host_shimmer_activity" => {
                Ok(self.arousal_components.host_shimmer_activity)
            }
            "expression_axis.arousal.dop_shimmer_activity" => {
                Ok(self.arousal_components.dop_shimmer_activity)
            }
            "expression_axis.arousal.dop_jitter_activity" => {
                Ok(self.arousal_components.dop_jitter_activity)
            }
            other => Err(MeloSoundError::UnknownArousalComponent { id: other.to_string() }),
        }
    }

    /// Set the number parameter `id` (a live parameter, an expression
    /// control or an Arousal component) to `value`. An identifier that names
    /// no number parameter is refused.
    pub fn set_param_f32(&mut self, id: &str, value: f32) -> Result<()> {
        if arousal_component_parameter(id).is_some() {
            return self.set_arousal_component(id, value);
        }
        match NUMBER_PARAMETERS.iter().find(|(parameter, _, _)| *parameter == id) {
            Some((_, set, _)) => set(self, value),
            None => Err(MeloSoundError::UnknownParameter { id: id.to_string() }),
        }
    }

    /// The value of the number parameter `id`. An identifier that names no
    /// number parameter, or one that cannot be read back, is refused.
    pub fn param_f32(&self, id: &str) -> Result<f32> {
        if arousal_component_parameter(id).is_some() {
            return self.arousal_component(id);
        }
        match NUMBER_PARAMETERS.iter().find(|(parameter, _, _)| *parameter == id) {
            Some((_, _, Some(get))) => get(self),
            _ => Err(MeloSoundError::UnknownParameter { id: id.to_string() }),
        }
    }

    pub fn set_arousal_component(&mut self, id: &str, value: f32) -> Result<()> {
        let Some(parameter) = arousal_component_parameter(id) else {
            return Err(MeloSoundError::UnknownArousalComponent { id: id.to_string() });
        };
        let value = live_param_in(value, parameter)?;
        match id {
            "expression_axis.arousal.richness" => self.arousal_components.richness = value,
            "expression_axis.arousal.doppelganger" => self.arousal_components.doppelganger = value,
            "expression_axis.arousal.brightness_offset" => {
                self.arousal_components.brightness_offset = value
            }
            "expression_axis.arousal.resonator_brightness" => {
                self.arousal_components.resonator_brightness = value
            }
            "expression_axis.arousal.resonator_decay" => {
                self.arousal_components.resonator_decay = value
            }
            "expression_axis.arousal.master_gain" => self.arousal_components.master_gain = value,
            "expression_axis.arousal.retained_energy" => {
                self.arousal_components.retained_energy = value;
                self.retained_energy_set_by_player = true;
            }
            "expression_axis.arousal.host_shimmer_activity" => {
                self.arousal_components.host_shimmer_activity = value
            }
            "expression_axis.arousal.dop_shimmer_activity" => {
                self.arousal_components.dop_shimmer_activity = value
            }
            "expression_axis.arousal.dop_jitter_activity" => {
                self.arousal_components.dop_jitter_activity = value
            }
            other => return Err(MeloSoundError::UnknownArousalComponent { id: other.to_string() }),
        }
        if is_ap2_activity_component(id) && self.arousal <= 0.0 {
            return Ok(());
        }
        self.apply_arousal_expression()
    }

    /// The current Blue Axis position `t` (dimensionless axis-units).
    pub fn blue_axis(&self) -> Result<f32> {
        Ok(self.blue_axis)
    }

    /// Move the Blue Axis: one scalar gesture that drives the three blues
    /// per-note tuning functions (Me nGen −5, Te nGen −4, Fi nGen +4) while
    /// leaving every other note class untouched. A value that is not finite
    /// or lies outside [-1, +1] is refused and changes nothing, as for every
    /// live parameter.
    /// Sounding voices of the blue classes retune in place — hold the chord,
    /// move the axis — and new note-ons pick up the current position; at 0 the
    /// axis is a bit-exact no-op in any tuning (D-BA5).
    pub fn set_blue_axis(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &BLUE_AXIS)?;
        if value == self.blue_axis {
            return Ok(());
        }
        self.blue_axis = value;
        self.refresh_active_dtf0_voices()
    }

    /// The Blue Axis deviation, in cents, for a note of generator class
    /// `n_gen` at the current axis position (0.0 for every non-blue class and
    /// whenever the axis is centered).
    pub fn blue_axis_delta_cents(&self, n_gen: i8) -> f64 {
        blue_axis_delta_for_voice(&self.blue_axis_eval, self.blue_axis, i32::from(n_gen))
    }

    /// Apply a cents deviation to a fundamental; `0.0` is a bit-exact no-op.
    fn apply_cents_offset_hz(f0_hz: f64, delta_cents: f64) -> f64 {
        if delta_cents == 0.0 {
            f0_hz
        } else {
            f0_hz * (delta_cents / 1200.0).exp2()
        }
    }

    pub fn set_dynamics_macro(&mut self, value: f32) -> Result<()> {
        let value = live_param(value, DYNAMICS_CONTROL.min, DYNAMICS_CONTROL.max, DYNAMICS_CONTROL.id)?;
        // Arousal's restore point stays alive while arousal is engaged;
        // discarding it here would strand the pre-arousal values forever.
        if !self.arousal_expression_active() {
            self.arousal_base = None;
        }
        if (self.dynamics_macro - value).abs() < 0.001 && self.dynamics_macro_base.is_some() {
            return Ok(());
        }
        if value == 0.0 && self.dynamics_macro == 0.0 && self.dynamics_macro_base.is_none() {
            return Ok(());
        }

        let base = self.capture_dynamics_macro_base()?;
        let numbers = self.current_sound_res()?.expression.dynamics;
        self.dynamics_macro = value;
        self.master_gain = base.master * (1.0 + numbers.master_gain_depth * value);
        self.core.set_master(self.master_gain);

        let volume =
            (base.volume + (1.0 - base.volume) * numbers.volume_depth * value).clamp(0.0, 1.0);
        let brightness = (base.brightness
            + (200.0 - base.brightness) * numbers.brightness_depth * value)
            .clamp(0.0, 200.0);
        let decay =
            (base.decay + (200.0 - base.decay) * numbers.decay_depth * value).clamp(1.0, 200.0);
        let snd = self.current_sound_mut()?;
        snd.global.volume = volume;
        snd.resonator.brightness = brightness;
        snd.resonator.decay = decay;
        self.update_string_voices()
    }

    fn active_arousal(&self) -> Option<f32> {
        let negative_scale = self
            .current_sound()
            .map(|snd| snd.expression.arousal.negative_scale)?;
        let effective = base_arousal_effective_axis(self.arousal, negative_scale);
        if effective.abs() > 0.001 {
            Some(effective)
        } else {
            None
        }
    }

    fn arousal_expression_active(&self) -> bool {
        self.arousal.abs() > 0.001 || self.arousal_components.any_active()
    }

    fn arousal_axis_sum(base: f32, component: f32) -> f32 {
        (base + component).clamp(-1.0, 1.0)
    }

    fn apply_arousal_expression(&mut self) -> Result<()> {
        if !self.arousal_expression_active() {
            if let Some(base) = self.arousal_base {
                self.master_gain = base.master;
                self.core.set_master(base.master);
                let snd = self.current_sound_mut()?;
                snd.resonator.brightness = base.brightness;
                snd.resonator.decay = base.decay;
            }
            self.arousal_base = None;
            return self.update_string_voices();
        }

        // Mirror of set_dynamics_macro: the dynamics macro's restore point
        // survives while that axis is engaged.
        if self.dynamics_macro.abs() < 0.001 {
            self.dynamics_macro_base = None;
        }
        let base = self.capture_arousal_base()?;
        let numbers = self.current_sound_res()?.expression.arousal;
        let master_axis = self.arousal_components.master_gain.clamp(-1.0, 1.0);
        self.master_gain = base.master
            * arousal_master_gain_multiplier(master_axis, &numbers.placement_parameters());
        self.core.set_master(self.master_gain);

        let base_arousal_axis = base_arousal_effective_axis(self.arousal, numbers.negative_scale);
        let brightness_axis = Self::arousal_axis_sum(
            base_arousal_axis,
            self.arousal_components.resonator_brightness,
        );
        let decay_axis =
            Self::arousal_axis_sum(base_arousal_axis, self.arousal_components.resonator_decay);
        let brightness = if brightness_axis >= 0.0 {
            base.brightness * (1.0 - numbers.resonator_brightness_depth * brightness_axis)
        } else {
            base.brightness
                + (200.0 - base.brightness) * numbers.resonator_brightness_depth * -brightness_axis
        }
        .clamp(0.0, 200.0);
        let decay = if decay_axis >= 0.0 {
            base.decay + (200.0 - base.decay) * numbers.resonator_decay_depth * decay_axis
        } else {
            base.decay + (base.decay - 1.0) * numbers.resonator_decay_depth * decay_axis
        }
        .clamp(1.0, 200.0);

        let snd = self.current_sound_mut()?;
        snd.resonator.brightness = brightness;
        snd.resonator.decay = decay;
        self.update_string_voices()
    }

    fn capture_arousal_base(&mut self) -> Result<ArousalBase> {
        if let Some(base) = self.arousal_base {
            return Ok(base);
        }
        let snd = self.current_sound_res()?;
        let base = ArousalBase {
            master: self.master_gain,
            brightness: snd.resonator.brightness,
            decay: snd.resonator.decay,
        };
        self.arousal_base = Some(base);
        Ok(base)
    }

    fn capture_dynamics_macro_base(&mut self) -> Result<DynamicsMacroBase> {
        if let Some(base) = self.dynamics_macro_base {
            return Ok(base);
        }
        let snd = self.current_sound_res()?;
        let base = DynamicsMacroBase {
            master: self.master_gain,
            volume: snd.global.volume,
            brightness: snd.resonator.brightness,
            decay: snd.resonator.decay,
        };
        self.dynamics_macro_base = Some(base);
        Ok(base)
    }

    pub fn vibrato_amount(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.vibrato.amount)
    }

    pub fn set_vibrato_amount(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &VIBRATO_AMOUNT)?;
        self.current_sound_mut()?.fx.vibrato.amount = value;
        self.update_string_voices()
    }

    pub fn vibrato_attack(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.vibrato.attack)
    }

    pub fn set_vibrato_attack(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &VIBRATO_ATTACK)?;
        self.current_sound_mut()?.fx.vibrato.attack = value;
        self.update_string_voices()
    }

    pub fn vibrato_speed(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.fx.vibrato.speed)
    }

    pub fn set_vibrato_speed(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &VIBRATO_SPEED)?;
        self.current_sound_mut()?.fx.vibrato.speed = value;
        Ok(())
    }

    pub fn set_motion_vibrato_intensity(&mut self, value: f32) -> Result<()> {
        let value = live_param(
            value,
            VIBRATO_INTENSITY_CONTROL.min,
            VIBRATO_INTENSITY_CONTROL.max,
            VIBRATO_INTENSITY_CONTROL.id,
        )?;
        self.motion_vibrato_intensity = value;
        let snd = self.current_sound_res()?;
        let (expression, sound_amount, attack) =
            (snd.expression, snd.fx.vibrato.amount, snd.fx.vibrato.attack);
        self.apply_periodic_intensities(&expression);
        let amount = sound_amount.max(self.motion_vibrato_amount);
        self.core.set_live_vibrato(amount, attack);
        Ok(())
    }

    /// The vibrato intensity control's value, read back through the current
    /// sound's depth exactly as it was applied.
    pub fn motion_vibrato_intensity(&self) -> f32 {
        match self.current_sound().map(|snd| snd.expression.vibrato_intensity.depth_max) {
            Some(depth_max) if depth_max > 0.0 => self.motion_vibrato_amount / depth_max,
            _ => self.motion_vibrato_intensity,
        }
    }

    pub fn set_tremolo_intensity(&mut self, value: f32) -> Result<()> {
        let value = live_param(
            value,
            TREMOLO_INTENSITY_CONTROL.min,
            TREMOLO_INTENSITY_CONTROL.max,
            TREMOLO_INTENSITY_CONTROL.id,
        )?;
        self.tremolo_intensity = value;
        if let Some(expression) = self.current_sound().map(|snd| snd.expression) {
            self.apply_periodic_intensities(&expression);
        }
        Ok(())
    }

    /// The tremolo intensity control's value, read back through the current
    /// sound's depth exactly as it was applied.
    pub fn tremolo_intensity(&self) -> f32 {
        match self.current_sound().map(|snd| snd.expression.tremolo_intensity.depth_max) {
            Some(depth_max) if depth_max > 0.0 => self.tremolo_depth / depth_max,
            _ => self.tremolo_intensity,
        }
    }

    pub fn tuning_generator_cents(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.generator_cents)
    }

    pub fn set_tuning_temperament(&mut self, temperament: &str) -> Result<()> {
        let temp_key = norm_temp_name(temperament);
        if !self.temps.contains_key(&temp_key) {
            return Err(MeloSoundError::UnknownTemperament {
                path: "tuning.temperament".into(),
                name: temperament.to_string(),
                live_sound: false,
            });
        }
        self.current_sound_mut()?.tuning.temperament = temperament.to_string();
        self.refresh_active_dtf0_voices()
    }

    pub fn set_tuning_generator_cents(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &TUNING_GENERATOR_CENTS)?;
        self.current_sound_mut()?.tuning.generator_cents = value;
        self.refresh_active_dtf0_voices()
    }

    pub fn tuning_period_cents(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.period_cents)
    }

    pub fn set_tuning_period_cents(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &TUNING_PERIOD_CENTS)?;
        self.current_sound_mut()?.tuning.period_cents = value;
        self.refresh_active_dtf0_voices()
    }

    pub fn tuning_reference_tone(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.reference_tone)
    }

    pub fn set_tuning_reference_tone(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &TUNING_REFERENCE_TONE)?;
        self.current_sound_mut()?.tuning.reference_tone = value;
        self.refresh_active_dtf0_voices()
    }

    /// Change the Reference Pitch by a lattice interval. The reference tone is
    /// multiplied by the size of `delta_n_per` periods plus `delta_n_gen`
    /// generators in the current regular tuning ([`transposed_reference_tone`]).
    /// Returns the new reference tone.
    pub fn transpose_reference_by_lattice_interval(
        &mut self,
        delta_n_per: i32,
        delta_n_gen: i32,
    ) -> Result<f32> {
        let next = transposed_reference_tone(delta_n_per, delta_n_gen, &self.current_sound_res()?.tuning)?;
        self.set_tuning_reference_tone(next)?;
        Ok(next)
    }

    pub fn prime_limit(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.prime_limit as f32)
    }

    pub fn set_prime_limit(&mut self, value: f32) -> Result<()> {
        let value = prime_limit_index(value)?;
        self.current_sound_mut()?.tuning.prime_limit = value;
        self.update_string_voices()
    }

    pub fn tone_diamond_x(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.tone_diamond.x)
    }

    /// Set the Tone Diamond's `x` and keep its `y`. A point outside the
    /// diamond is refused and changes nothing; a caller that moves both
    /// coordinates sets them together with [`Self::set_tone_diamond`].
    pub fn set_tone_diamond_x(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &TONE_DIAMOND_X)?;
        let y = self.current_sound_res()?.tuning.tone_diamond.y;
        self.set_tone_diamond(value, y)
    }

    pub fn tone_diamond_y(&self) -> Result<f32> {
        Ok(self.current_sound_res()?.tuning.tone_diamond.y)
    }

    /// Set the Tone Diamond's `y` and keep its `x`. A point outside the
    /// diamond is refused and changes nothing.
    pub fn set_tone_diamond_y(&mut self, value: f32) -> Result<()> {
        let value = live_param_in(value, &TONE_DIAMOND_Y)?;
        let x = self.current_sound_res()?.tuning.tone_diamond.x;
        self.set_tone_diamond(x, value)
    }

    /// Set the Tone Diamond point `(x, y)` with both coordinates together.
    /// A point outside the diamond is refused and changes nothing; the held
    /// voices are retuned to the new point.
    pub fn set_tone_diamond(&mut self, x: f32, y: f32) -> Result<()> {
        let point = tone_diamond_point(x, y)?;
        self.current_sound_mut()?.tuning.tone_diamond = point;
        self.refresh_active_dtf0_voices()
    }

    /// Maximum simultaneous voices; released tails are stolen before held voices.
    pub const fn voice_capacity(&self) -> usize {
        MAX_VOICES
    }

    /// Number of currently-allocated voices (≤ `MAX_VOICES`).
    pub fn active_voice_count(&self) -> usize {
        self.core.active_voice_count()
    }

    /// The held 2032 note whose voice the next note-on will take, if any.
    /// `None` while a voice is free, when a voice that is already releasing
    /// gives way, or when the voice that gives way was not started as a 2032
    /// note. An instrument ends that note explicitly before it starts the new
    /// one, so every listener receives a matched note end.
    pub fn held_note_2032_taken_by_next_note_on(&self) -> Option<u16> {
        match self.core.next_voice_start() {
            VoiceStart::StoleOldest(id) if vid_is_dtf0(id) => Some(vid_dtf0_note(id)),
            _ => None,
        }
    }

    /// Number of temperaments loaded from the library.
    pub fn temperament_count(&self) -> usize {
        self.temps.len()
    }

    /// The name of the first temperament of the library, in the order the
    /// library lists them, that has a tuning snapshot's exact definition:
    /// the snapshot's canonical mapping is the temperament's prime map, and
    /// the snapshot's commas contain the temperament's comma. Refuses with
    /// [`MeloSoundError::NoTemperamentWithExactDefinition`] when none has it.
    pub fn temperament_with_exact_definition(
        &self,
        canonical_mapping: &str,
        comma_monzos: &[[i32; 5]],
    ) -> Result<&str> {
        self.temp_order
            .iter()
            .filter_map(|key| self.temps.get(key))
            .find(|temp| temp.has_exact_definition(canonical_mapping, comma_monzos))
            .map(|temp| temp.name.as_str())
            .ok_or(MeloSoundError::NoTemperamentWithExactDefinition)
    }

    fn note_on_key(&mut self, key: EngineVoiceKey, freq_hz: f32, velocity: f32) -> VoiceStart {
        let arousal = self.active_arousal();
        let arousal_components = self.arousal_components;
        let Self {
            live_sound,
            sounds,
            current,
            temps,
            core,
            mode_scratch,
            modes_out,
            mic_gain,
            motion_vibrato_amount,
            ..
        } = self;
        let snd = match live_sound.as_ref().or_else(|| sounds.get(current.as_str())) {
            Some(s) => s,
            None => return VoiceStart::Started,
        };
        // Place partials with THIS preset's temperament (magic, hanson, … not always syntonic).
        let Ok(temp) = temp_for_in(temps, snd) else {
            return VoiceStart::Started;
        };
        string_modes_with_arousal_into(
            snd,
            temp,
            freq_hz,
            MAX_MODES,
            core.sr(),
            arousal,
            arousal_components,
            mode_scratch,
            modes_out,
        );
        let params = live_voice_params_for(snd, *mic_gain, *motion_vibrato_amount);
        core.start_voice(key.vid(), freq_hz, modes_out, &params, velocity)
    }

    pub fn note_on(&mut self, freq_hz: f32, velocity: f32) {
        let _ = self.note_on_key(EngineVoiceKey::Hz(freq_hz.to_bits()), freq_hz, velocity);
    }

    /// The pitch, as a frequency in Hz, of the note at lattice position
    /// `(nPer, nGen)` under the component's current tuning. A Blue Axis bend
    /// is a transitory effect and is not included. It starts and releases
    /// nothing. The component starts a note at a lattice position through the
    /// position's 2032 note; this function and the `f0_hz` of the note-on and
    /// note-off replies come from the same DTf0 decode (`dtf0_frequency`,
    /// `KERN-019`), so the two cannot disagree. A
    /// successful call asks for no memory, so a component that renders audio
    /// may ask while it renders (`KERN-017`, `RT-001`). A position the 2032
    /// note table does not hold is refused with
    /// [`MeloSoundError::LatticeOutOfRange`], which states the range the table
    /// holds; with no sound loaded the call is refused as note-on is, with
    /// [`MeloSoundError::NoInstrument`].
    pub fn note_frequency(&self, n_per: i32, n_gen: i32) -> Result<f64> {
        let snd = self.current_sound_res()?;
        let note = dtf0_note_at(n_per, n_gen)?;
        let tuning = snd.tuning.dt_tuning()?;
        Ok(dtf0_frequency(note, &tuning, self.dtf0_map_for(snd)?)?.f0_hz)
    }

    /// Starts the 2032 note `note` at the frequency it sounds at, the Blue
    /// Axis offset included, and returns that frequency beside the note's
    /// DTf0 decode. The real-time note-on of `melo-api` puts the frequency in
    /// its export event.
    pub fn note_on_2032_with_sounding_pitch(
        &mut self,
        note: u16,
        velocity: f32,
    ) -> Result<Dtf0SoundingOutput> {
        let out = {
            let snd = self.current_sound_res()?;
            let tuning = snd.tuning.dt_tuning()?;
            dtf0_sounding(note, &tuning, self.dtf0_map_for(snd)?, &self.blue_axis_eval, self.blue_axis)?
        };
        let _ = self.note_on_key(EngineVoiceKey::Dtf0(note), out.f0_hz as f32, velocity);
        Ok(out)
    }

    /// Starts the 2032 note `note` and returns its DTf0 decode: its `f0_hz`
    /// is the note's pitch without the Blue Axis bend and equals
    /// [`ModalEngine::note_frequency`] for the note's lattice position. The
    /// voice itself starts at the bent frequency.
    pub fn note_on_2032(&mut self, note: u16, velocity: f32) -> Result<Dtf0Output> {
        self.note_on_2032_with_sounding_pitch(note, velocity)
            .map(|output| output.trace)
    }

    pub fn note_off(&mut self, freq_hz: f32) {
        self.core
            .release(EngineVoiceKey::Hz(freq_hz.to_bits()).vid());
    }

    /// Releases the 2032 note `note` and returns its DTf0 decode, whose
    /// `f0_hz` is the note's pitch without the Blue Axis bend, as for
    /// [`ModalEngine::note_on_2032`].
    pub fn note_off_2032(&mut self, note: u16) -> Result<Dtf0Output> {
        // Release first, unconditionally: the voice key is the note index
        // alone, and release on a missing key is a harmless no-op, so the
        // informational frequency lookup below must never gate it - an Err
        // there would otherwise strand the voice forever.
        self.core.release(EngineVoiceKey::Dtf0(note).vid());
        let (tuning, ji_map) = match self.current_sound() {
            Some(snd) => (snd.tuning.dt_tuning()?, self.dtf0_map_for(snd)?.clone()),
            None => return Err(MeloSoundError::NoInstrument),
        };
        Ok(dtf0_frequency(note, &tuning, &ji_map)?)
    }

    pub fn all_off(&mut self) {
        self.core.release_all();
    }

    /// Fill stereo `(left, right)`. (Mono hosts can pass the same slice twice or sum.)
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_with_input(&[], left, right);
    }

    /// Like [`render`](Self::render) but feeds host audio (`input`, mono) to mic (exciter type 2)
    /// voices — 2032's `p Mic: adc~ -> *~ mic -> resonators~`. Non-mic voices ignore it; pass `&[]`
    /// for none. `input` is read positionally per output sample.
    pub fn render_with_input(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        let g = {
            let snd = match self.current_sound() {
                Some(s) => s,
                None => return,
            };
            let (body_direct, body_wet) = body_xfade_gains(snd.body.xfade);
            GlobalRender {
                volume: snd.volume(),
                reverb_mix: snd.fx.reverb.mix.clamp(0.0, 1.0),
                body_direct,
                body_wet,
                vib_speed_hz: if self.motion_vibrato_amount > 0.0 {
                    self.motion_vibrato_speed_hz
                } else {
                    snd.fx.vibrato.speed
                },
                tremolo_depth: self.tremolo_depth,
                tremolo_speed_hz: self.tremolo_speed_hz,
                room_size: snd.fx.reverb.room_size,
                damping: snd.fx.reverb.damping,
            }
        };
        self.core.render(input, left, right, &g);
        // Voices that finished their release are gone from the core; free
        // their host slots so the ids can be reused and the query surface
        // stays truthful.
        for slot in self.host_voices.iter_mut() {
            if slot.active && !self.core.has_voice(EngineVoiceKey::Host(slot.id).vid()) {
                *slot = HostVoiceSlot::EMPTY;
            }
        }
    }

    // --- host-addressable opaque-voice surface -----------------------------
    //
    // Every operation is keyed by a caller-supplied 32-bit id, validated
    // before it touches the core, and
    // free of allocation after construction (RT-001, RT-003). Lattice
    // metadata stays here, above `dt-sound`; pitch is composed exactly once
    // in `host_voice_sounding_hz` (base → Blue Axis → lattice tuning delta →
    // per-note expression) and placed by the one canonical partial pipeline.

    /// Start a host voice at `base_hz` (the host's exact sounding pitch before
    /// any expression) with optional lattice identity. Errors: duplicate active
    /// id, missing instrument, non-finite/non-positive frequency, non-finite
    /// velocity, out-of-scope `nGen`. Returns the core's steal disposition;
    /// a stolen host voice's slot is freed here.
    pub fn host_voice_start(
        &mut self,
        id: u32,
        base_hz: f32,
        velocity: f32,
        lattice: Option<HostVoiceLattice>,
    ) -> std::result::Result<HostVoiceStart, HostVoiceError> {
        if self.current_sound().is_none() {
            return Err(HostVoiceError::NoInstrument);
        }
        if !(base_hz.is_finite() && base_hz > 0.0) {
            return Err(HostVoiceError::InvalidFrequency);
        }
        if !velocity.is_finite() {
            return Err(HostVoiceError::InvalidVelocity);
        }
        if let Some(l) = lattice {
            if !(melo_note_class_min_ngen()..=melo_note_class_max_ngen()).contains(&l.n_gen) {
                return Err(HostVoiceError::LatticeOutOfScope);
            }
        }
        if self.host_slot_index(id).is_some() {
            return Err(HostVoiceError::DuplicateActive(id));
        }
        let free = match self.host_voices.iter().position(|s| !s.active) {
            Some(i) => i,
            // The metadata table and the core bank have the same capacity, so
            // a full table means the core is full too; it will steal — free
            // the stolen slot below. Until then reuse the oldest slot.
            None => self.oldest_host_slot_index(),
        };
        self.host_voice_age += 1;
        let slot = HostVoiceSlot {
            active: true,
            id,
            base_hz,
            expression_cents: 0.0,
            lattice,
            age: self.host_voice_age,
        };
        let sounding_hz = host_voice_sounding_hz(
            &slot,
            &self.blue_axis_eval,
            self.blue_axis,
            &self.current_sound().expect("checked above").tuning,
            self.host_tuning_origin,
        );
        let core_outcome = self.note_on_key(EngineVoiceKey::Host(id), sounding_hz, velocity);
        let mut stolen_host = None;
        if let VoiceStart::StoleReleasing(vid) | VoiceStart::StoleOldest(vid) = core_outcome {
            if vid_is_host(vid) {
                let stolen = vid_host_id(vid);
                stolen_host = Some(stolen);
                if let Some(i) = self.host_slot_index(stolen) {
                    self.host_voices[i] = HostVoiceSlot::EMPTY;
                }
            }
        }
        let outcome = match core_outcome {
            VoiceStart::Started => HostVoiceStart::Started,
            VoiceStart::StoleReleasing(_) => HostVoiceStart::StoleReleasing(stolen_host),
            VoiceStart::StoleOldest(_) => HostVoiceStart::StoleOldest(stolen_host),
        };
        // Place the new voice's slot (the stolen slot may have been the one we
        // picked, which is fine: it is free now).
        let idx = if self.host_voices[free].active && self.host_voices[free].id != id {
            self.host_voices
                .iter()
                .position(|s| !s.active)
                .unwrap_or(free)
        } else {
            free
        };
        self.host_voices[idx] = slot;
        Ok(outcome)
    }

    /// Release (note off) the host voice `id`; its tail keeps sounding and the
    /// id stays reserved until the tail ends.
    pub fn host_voice_release(&mut self, id: u32) -> std::result::Result<(), HostVoiceError> {
        if self.host_slot_index(id).is_none() {
            return Err(HostVoiceError::NotFound(id));
        }
        self.core.release(EngineVoiceKey::Host(id).vid());
        Ok(())
    }

    /// Apply a per-note tuning expression (an absolute offset in cents from
    /// the voice's pitch) to the held voice `id`, retuning it in place
    /// without restriking. Non-finite cents are refused.
    pub fn host_voice_set_expression_cents(
        &mut self,
        id: u32,
        cents: f32,
    ) -> std::result::Result<(), HostVoiceError> {
        if !cents.is_finite() {
            return Err(HostVoiceError::InvalidCents);
        }
        let idx = self
            .host_slot_index(id)
            .ok_or(HostVoiceError::NotFound(id))?;
        self.host_voices[idx].expression_cents = cents;
        self.retune_host_voice(idx);
        Ok(())
    }

    /// Attach (or replace) the lattice identity of the held host voice `id`;
    /// the voice retunes in place if the identity changes its sounding pitch
    /// (Blue Axis / live tuning delta).
    pub fn host_voice_set_lattice(
        &mut self,
        id: u32,
        lattice: HostVoiceLattice,
    ) -> std::result::Result<(), HostVoiceError> {
        if !(melo_note_class_min_ngen()..=melo_note_class_max_ngen()).contains(&lattice.n_gen) {
            return Err(HostVoiceError::LatticeOutOfScope);
        }
        let idx = self
            .host_slot_index(id)
            .ok_or(HostVoiceError::NotFound(id))?;
        self.host_voices[idx].lattice = Some(lattice);
        self.retune_host_voice(idx);
        Ok(())
    }

    /// Query one host voice (held or releasing).
    pub fn host_voice(&self, id: u32) -> Option<HostVoiceInfo> {
        let idx = self.host_slot_index(id)?;
        let slot = &self.host_voices[idx];
        let vid = EngineVoiceKey::Host(id).vid();
        Some(HostVoiceInfo {
            id,
            base_hz: slot.base_hz,
            sounding_hz: self.core.voice_f0_by_id(vid).unwrap_or(slot.base_hz),
            lattice: slot.lattice,
            expression_cents: slot.expression_cents,
            releasing: self.core.voice_is_releasing(vid),
            age: slot.age,
        })
    }

    /// Number of host voices currently reserved (held or releasing).
    pub fn host_voice_count(&self) -> usize {
        self.host_voices.iter().filter(|s| s.active).count()
    }

    /// Release every host voice (their tails keep sounding).
    pub fn host_voices_release_all(&mut self) {
        for slot in self.host_voices.iter() {
            if slot.active {
                self.core.release(EngineVoiceKey::Host(slot.id).vid());
            }
        }
    }

    /// Hard reset: drop every voice immediately (host voices, and voices
    /// started by frequency or by 2032 note number) and clear
    /// the body/reverb delay lines, silencing the engine without a tail — the
    /// panic / deactivate path. No allocation.
    pub fn all_voices_reset(&mut self) {
        self.core.reset_audio_state();
        for slot in self.host_voices.iter_mut() {
            *slot = HostVoiceSlot::EMPTY;
        }
    }

    /// Adopt an instrument prepared off the audio thread by
    /// [`prepare_instrument`]: swaps the prepared MeloPresto Sound and name into the
    /// engine, loads the prepared body modes, and resets the per-instrument
    /// expression bases exactly like [`Self::set_instrument`] — without any
    /// allocation on this thread (the previous live sound moves into
    /// `prepared`, for the caller to drop off the audio thread). Held voices
    /// keep sounding with their current modes; callers that want an
    /// instrument change to end them release them first.
    ///
    /// Refuses, before it changes anything, a prepared sound that names a
    /// temperament or a body this component's library lacks; `prepared` is
    /// then left as it was. Only a refusal asks for memory.
    pub fn adopt_prepared_instrument(&mut self, prepared: &mut PreparedInstrument) -> Result<()> {
        if let Some(sound) = prepared.sound.as_ref() {
            refuse_names_the_library_lacks(&self.temps, &self.bodies, sound, "", true)?;
        }
        std::mem::swap(&mut self.current, &mut prepared.name);
        std::mem::swap(&mut self.live_sound, &mut prepared.sound);
        self.core.load_body(&prepared.body_modes);
        self.reset_expression_bases();
        self.capture_host_tuning_origin();
        Ok(())
    }

    /// The catalog copies of every loaded MeloPresto Sound, in [`Self::instruments`]
    /// order, plus the bodies — for callers that prepare instrument switches
    /// off the audio thread (see [`prepare_instrument`]).
    pub fn catalog(&self) -> (Vec<MeloSound>, Vec<Body>) {
        let sounds = self
            .order
            .iter()
            .filter_map(|name| self.sounds.get(name).cloned())
            .collect();
        let bodies = self.bodies.values().cloned().collect();
        (sounds, bodies)
    }

    fn host_slot_index(&self, id: u32) -> Option<usize> {
        self.host_voices.iter().position(|s| s.active && s.id == id)
    }

    fn oldest_host_slot_index(&self) -> usize {
        let mut best = 0;
        for (i, s) in self.host_voices.iter().enumerate() {
            if s.age < self.host_voices[best].age {
                best = i;
            }
        }
        best
    }

    /// Recompute one host voice's sounding pitch and retune it in place.
    fn retune_host_voice(&mut self, idx: usize) {
        let arousal = self.active_arousal();
        let arousal_components = self.arousal_components;
        let blue_axis = self.blue_axis;
        let host_tuning_origin = self.host_tuning_origin;
        let Self {
            live_sound,
            sounds,
            current,
            temps,
            core,
            mode_scratch,
            modes_out,
            mic_gain,
            motion_vibrato_amount,
            blue_axis_eval,
            host_voices,
            ..
        } = self;
        let snd = match live_sound.as_ref().or_else(|| sounds.get(current.as_str())) {
            Some(s) => s,
            None => return,
        };
        let slot = &host_voices[idx];
        let f0 = host_voice_sounding_hz(
            slot,
            blue_axis_eval,
            blue_axis,
            &snd.tuning,
            host_tuning_origin,
        );
        let Ok(temp) = temp_for_in(temps, snd) else {
            return;
        };
        string_modes_with_arousal_into(
            snd,
            temp,
            f0,
            MAX_MODES,
            core.sr(),
            arousal,
            arousal_components,
            mode_scratch,
            modes_out,
        );
        let params = live_voice_params_for(snd, *mic_gain, *motion_vibrato_amount);
        core.retune_voice(EngineVoiceKey::Host(slot.id).vid(), &params, f0, modes_out);
    }
}

/// An instrument switch prepared off the audio thread: an owned copy of the
/// MeloPresto Sound, its name, and its body modes — everything
/// [`ModalEngine::adopt_prepared_instrument`] needs to swap in without
/// allocating. Build one with [`prepare_instrument`].
pub struct PreparedInstrument {
    name: String,
    sound: Option<MeloSound>,
    body_modes: Vec<ResonatorMode>,
}

impl PreparedInstrument {
    /// The prepared instrument's name (after adoption: the previous live
    /// sound's name, if any).
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Prepare an instrument switch off the audio thread from a catalog copy of
/// the MeloPresto Sound and the body it names. A sound whose body is `(none)`
/// states that it has no body: the body bank is then emptied, exactly as
/// `rebuild_body` does, and `body` is not read. Any other sound is refused
/// unless `body` is the body it names. Allocates; never call on the audio
/// thread.
pub fn prepare_instrument(sound: &MeloSound, body: Option<&Body>) -> Result<PreparedInstrument> {
    let body_modes = match body {
        _ if states_no_body(&sound.body.model) => Vec::new(),
        Some(body) if body.name == sound.body.model => body_modes(body),
        _ => {
            return Err(MeloSoundError::UnknownBody {
                path: "body.model".into(),
                name: sound.body.model.clone(),
                live_sound: false,
            })
        }
    };
    Ok(PreparedInstrument {
        name: sound.meta.name.clone(),
        sound: Some(sound.clone()),
        body_modes,
    })
}

/// `melo-note-class`'s `MIN_NGEN`/`MAX_NGEN` re-stated through the crate's own
/// dependency so the lattice scope has one source (the kernel note-class crate).
fn melo_note_class_min_ngen() -> i32 {
    melo_note_class::MIN_NGEN
}

fn melo_note_class_max_ngen() -> i32 {
    melo_note_class::MAX_NGEN
}

/// The one place a host voice's pitch is composed (API-007, NAM-002): the
/// host's exact base frequency, then the Blue Axis deviation for the voice's
/// generator class, then the live Dynamic Tonality tuning delta
/// `nGen·Δgenerator + nPer·Δperiod` relative to the selected MeloPresto Sound's
/// authored tuning (the exact lattice derivative of the note's identity), then
/// the per-note tuning expression. A voice without lattice identity receives
/// only the expression — nothing that would require knowing its lattice
/// position is invented for it.
fn host_voice_sounding_hz(
    slot: &HostVoiceSlot,
    blue_eval: &BlueAxisEvaluator,
    blue_axis: f32,
    tuning: &Tuning,
    origin: (f32, f32),
) -> f32 {
    let mut cents = slot.expression_cents as f64;
    if let Some(l) = slot.lattice {
        cents += blue_axis_delta_for_voice(blue_eval, blue_axis, i32::from(l.n_gen));
        let d_gen = (tuning.generator_cents - origin.0) as f64;
        let d_per = (tuning.period_cents - origin.1) as f64;
        cents += l.n_gen as f64 * d_gen + l.n_per as f64 * d_per;
    }
    ModalEngine::apply_cents_offset_hz(slot.base_hz as f64, cents) as f32
}

/// The temperament a sound names, looked up and nothing else. Every path
/// that adopts a sound has refused one whose temperament the library lacks
/// (`refuse_names_the_library_lacks`), so the lookup finds it. Were it not
/// to, a debug build stops here and a release build answers
/// [`MeloSoundError::NoTemperament`], which asks for no memory and does not
/// panic. Allocation-free (live path, `RT-001`).
fn temp_for_in<'a>(temps: &'a HashMap<String, Temperament>, snd: &MeloSound) -> Result<&'a Temperament> {
    let found = find_norm(temps, &snd.tuning.temperament);
    debug_assert!(found.is_some(), "temperament {:?} was adopted unrefused", snd.tuning.temperament);
    found.ok_or(MeloSoundError::NoTemperament)
}

/// The DTf0 just-intonation map of the temperament a sound names, looked
/// up and nothing else, exactly as [`temp_for_in`]. Allocation-free (live
/// path, `RT-001`).
fn dtf0_map_for_in<'a>(
    ji_maps: &'a HashMap<String, Dtf0JiMap>,
    snd: &MeloSound,
) -> Result<&'a Dtf0JiMap> {
    let found = find_norm(ji_maps, &snd.tuning.temperament);
    debug_assert!(found.is_some(), "temperament {:?} was adopted unrefused", snd.tuning.temperament);
    found.ok_or(MeloSoundError::NoTemperament)
}

fn live_voice_params_for(
    snd: &MeloSound,
    mic_gain: f32,
    motion_vibrato_amount: f32,
) -> VoiceParams {
    let mut params = snd.voice_params();
    params.mic = mic_gain;
    params.vib_amount = params.vib_amount.max(motion_vibrato_amount);
    params
}


#[cfg(test)]
mod tests {
    use super::*;
    use dt_synth::ModalVoice;
    use dt_tuning::Dtf0JiSide;

    #[test]
    fn live_parameter_table_is_consistent() {
        for (i, parameter) in LIVE_PARAMETERS.iter().enumerate() {
            assert!(parameter.min <= parameter.max, "{}", parameter.id);
            if let Some(default) = parameter.default {
                assert!(
                    (parameter.min..=parameter.max).contains(&default),
                    "default of {}",
                    parameter.id
                );
            }
            for other in &LIVE_PARAMETERS[i + 1..] {
                assert_ne!(parameter.id, other.id);
            }
        }
        assert_eq!(LIVE_PARAMETERS.len(), 45);
    }

    const PRIVATE_DTF0_FIXTURE_ENV: &str = "MELO_PRIVATE_DTF0_FIXTURE";
    const PRIVATE_2032_TEMPERAMENTS_ENV: &str = "MELO_PRIVATE_2032_TEMPERAMENTS";

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0Fixture {
        schema: String,
        tolerances: Dtf0FixtureTolerances,
        missing_ji_notes: Dtf0MissingJiNotes,
        vectors: Vec<Dtf0FixtureVector>,
    }

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0FixtureTolerances {
        rust_js_parity_relative: f64,
        match_to_2032_cents: f64,
    }

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0MissingJiNotes {
        status: String,
    }

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0FixtureVector {
        name: String,
        source_kind: String,
        input: Dtf0FixtureInput,
        expected: Dtf0FixtureExpected,
    }

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0FixtureInput {
        note: u16,
        temperament: String,
        generator_cents: f64,
        period_cents: f64,
        reference_tone: f64,
        tone_diamond: ToneDiamond,
    }

    #[derive(Debug, serde::Deserialize)]
    struct Dtf0FixtureExpected {
        lambda: f64,
        gamma: f64,
        regular_cents: f64,
        ji_side: String,
        ji_cents: Option<f64>,
        cents_total: f64,
        f0_hz: f64,
    }

    /// The four tests that compare the Kernel with 2032 need two private
    /// inputs that are not in this repository. They are marked `#[ignore]`
    /// with the reason, so a test run reports them as ignored and never as
    /// passed. Run them with both variables set and `--ignored`; a missing
    /// input is then a failure, not a skip.
    const PRIVATE_INPUTS: &str = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored";

    fn load_dtf0_fixture() -> Dtf0Fixture {
        let path = std::env::var(PRIVATE_DTF0_FIXTURE_ENV)
            .unwrap_or_else(|_| panic!("{PRIVATE_DTF0_FIXTURE_ENV} is not set; {PRIVATE_INPUTS}"));
        let json = std::fs::read_to_string(&path).unwrap_or_else(|err| {
            panic!("failed to read {PRIVATE_DTF0_FIXTURE_ENV}={path}: {err}")
        });
        serde_json::from_str(&json).expect("DTf0 reference fixture should parse")
    }

    fn load_2032_ji_map(name: &str) -> Dtf0JiMap {
        let dir = std::env::var(PRIVATE_2032_TEMPERAMENTS_ENV).unwrap_or_else(|_| {
            panic!("{PRIVATE_2032_TEMPERAMENTS_ENV} is not set; {PRIVATE_INPUTS}")
        });
        let path = std::path::Path::new(&dir).join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|err| {
            panic!("failed to read {}: {err}", path.display())
        });
        Dtf0JiMap::from_2032_temperament_str(&text).unwrap_or_else(|err| {
            panic!(
                "failed to load 2032 temperament map from {}: {err}",
                path.display()
            )
        })
    }

    fn cents_delta(a: f64, b: f64) -> f64 {
        (1200.0 * (a / b).log2()).abs()
    }

    fn syntonic() -> Temperament {
        Temperament {
            name: "Syntonic".into(),
            period_cents: Range3 {
                min: 1184.0,
                default: 1200.0,
                max: 1215.75,
            },
            generator: Generator {
                cents: Range3 {
                    min: 685.71,
                    default: 700.0,
                    max: 720.0,
                },
            },
            prime_map_11limit: vec![vec![1, 1, 0, -3, 11], vec![0, 1, 4, 10, -13]],
            comma_5limit: [-4, 4, -1],
            partials: Partials {
                n_period: vec![Some(0), Some(1), Some(1), Some(2), Some(0), Some(2), None],
                n_generator: vec![Some(0), Some(0), Some(1), Some(0), Some(4), Some(1), None],
            },
        }
    }

    fn a_sound() -> MeloSound {
        MeloSound {
            melo_sound_version: "0.1".into(),
            meta: Meta {
                name: "t".into(),
                source: None,
                authors: Vec::new(),
                rights: None,
                extra: HashMap::new(),
            },
            tuning: Tuning {
                temperament: "syntonic".into(),
                generator_cents: 700.0,
                period_cents: 1200.0,
                prime_limit: 2,
                reference_tone: 440.0,
                tone_diamond: ToneDiamond::new(0.0, 0.0),
            },
            body: BodyRef {
                model: "CELLO".into(),
                model_index: None,
                xfade: 20.0,
            },
            exciter: Exciter {
                type_name: "impact".into(),
                type_id: 0.0,
                pluck: Pluck { position: 50.0, size: 100.0 },
                impact: Impact { hardness: 50.0 },
                continuous: Continuous { fade: 0.0, pitch: 200.0f32.sqrt(), q: 1.0 },
                // All zeros is the list dt-synth expands to 2032's own
                // envelope (15 ms, 100 ms, 0.707, 500 ms).
                bow: Adsr4 { attack: 15.0, decay: 100.0, sustain: 141.40001, release: 500.0 },
                noise: Adsr4 { attack: 15.0, decay: 100.0, sustain: 141.40001, release: 500.0 },
            },
            resonator: ResonatorParams {
                material: 0.0,
                brightness: 0.0,
                decay: 100.0,
                note_off_decay: 10.0,
            },
            fx: Fx {
                reverb: Reverb { mix: 0.15, damping: 0.3, room_size: 0.5 },
                vibrato: Vibrato { amount: 0.0, attack: 0.0, speed: 0.0 },
            },
            global: GlobalParams { volume: 0.5 },
            expression: library_expression(),
        }
    }

    /// The expression numbers every library sound states: the values the
    /// engine compiled in before each sound stated its own.
    fn library_expression() -> Expression {
        Expression {
            arousal: ArousalExpression {
                negative_scale: 0.25,
                retained_energy: 0.65,
                richness_band_boost_max: 4.0,
                doppelganger_width_erb_fraction_max: 0.35,
                doppelganger_width_exponent: 1.5,
                doppelganger_pair_energy_max: 0.80,
                doppelganger_pair_energy_ceiling: 0.95,
                brightness_offset_max: -120.0,
                brightness_tilt_divisor: 50.0,
                brightness_tilt_exponent: 0.35,
                master_gain_db_max: 6.0,
                resonator_brightness_depth: 0.80,
                resonator_decay_depth: 0.65,
                host_shimmer_depth: 0.85,
                host_shimmer_rate_hz: 4.1,
                doppelganger_shimmer_depth: 0.90,
                doppelganger_shimmer_rate_hz: 5.3,
                doppelganger_jitter_depth: 0.18,
                doppelganger_jitter_rate_hz: 6.7,
            },
            dynamics: DynamicsExpression {
                master_gain_depth: 0.15,
                volume_depth: 0.35,
                brightness_depth: 0.35,
                decay_depth: 0.20,
            },
            vibrato_intensity: PeriodicIntensityExpression {
                depth_max: 0.03,
                rate_min_hz: 4.5,
                rate_max_hz: 7.0,
            },
            tremolo_intensity: PeriodicIntensityExpression {
                depth_max: 0.75,
                rate_min_hz: 4.5,
                rate_max_hz: 7.0,
            },
        }
    }

    #[test]
    fn every_library_sound_states_the_expression_numbers_bit_for_bit() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library/sounds");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).expect("library sounds") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("melosound") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read sound");
            let sound = read_melo_sound_str(&text).expect("library sound");
            let stated = serde_json::to_value(sound.expression).expect("encode");
            let expected = serde_json::to_value(library_expression()).expect("encode");
            assert_eq!(stated, expected, "{}", path.display());
            // Equal as JSON is not enough: compare every f32 bit pattern.
            let bits = |e: Expression| -> Vec<u32> {
                let a = e.arousal;
                let d = e.dynamics;
                let v = e.vibrato_intensity;
                let t = e.tremolo_intensity;
                [
                    a.negative_scale, a.retained_energy, a.richness_band_boost_max,
                    a.doppelganger_width_erb_fraction_max, a.doppelganger_width_exponent,
                    a.doppelganger_pair_energy_max, a.doppelganger_pair_energy_ceiling,
                    a.brightness_offset_max, a.brightness_tilt_divisor,
                    a.brightness_tilt_exponent, a.master_gain_db_max,
                    a.resonator_brightness_depth, a.resonator_decay_depth,
                    a.host_shimmer_depth, a.host_shimmer_rate_hz,
                    a.doppelganger_shimmer_depth, a.doppelganger_shimmer_rate_hz,
                    a.doppelganger_jitter_depth, a.doppelganger_jitter_rate_hz,
                    d.master_gain_depth, d.volume_depth, d.brightness_depth, d.decay_depth,
                    v.depth_max, v.rate_min_hz, v.rate_max_hz,
                    t.depth_max, t.rate_min_hz, t.rate_max_hz,
                ]
                .iter()
                .map(|x| x.to_bits())
                .collect()
            };
            assert_eq!(bits(sound.expression), bits(library_expression()), "{}", path.display());
            count += 1;
        }
        assert_eq!(count, 30);
    }

    #[test]
    fn an_expression_entry_of_the_retired_shape_is_refused() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/sounds/harpsichord.melosound"
        );
        let mut sound: Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("JSON");
        sound["expression"]["mappings"] = serde_json::json!([]);
        assert!(read_melo_sound_str(&sound.to_string()).is_err());
        sound["expression"] = serde_json::json!({"_note": "x", "mappings": []});
        assert!(read_melo_sound_str(&sound.to_string()).is_err());
    }

    #[test]
    fn expression_numbers_outside_their_ranges_are_refused() {
        let mut snd = a_sound();
        snd.fx.vibrato.speed = 5.0;
        validate_melo_sound(&snd).expect("the library numbers are valid");
        snd.expression.vibrato_intensity.depth_max = 0.05;
        snd.expression.tremolo_intensity.rate_min_hz = 8.0;
        snd.expression.arousal.host_shimmer_rate_hz = f32::NAN;
        let diagnostics = validate_melo_sound(&snd).expect_err("refused");
        let fault = |path: &str| {
            diagnostics.iter().find(|d| d.path == path).map(|d| d.fault.clone())
        };
        assert_eq!(
            fault("expression.vibrato_intensity.depth_max"),
            Some(MeloSoundFault::OutOfRange { value: 0.05, min: 0.0, max: 0.03 })
        );
        assert_eq!(
            fault("expression.tremolo_intensity.rate_min_hz"),
            Some(MeloSoundFault::Exceeds {
                value: 8.0,
                other_path: "expression.tremolo_intensity.rate_max_hz".into(),
                other: snd.expression.tremolo_intensity.rate_max_hz,
            })
        );
        assert_eq!(fault("expression.arousal.host_shimmer_rate_hz"), Some(MeloSoundFault::NotFinite));
    }

    // --- Blue Axis: blues-dataset conformance (contract rows 1, 2, 8) ------

    const BLUE_CLASSES: [i8; 3] = [-5, -4, 4];
    const BLUE_ALIGNMENT_POSITIONS: [f64; 6] = [-1.0, -0.474, 0.0, 0.153, 0.445, 1.0];

    fn blues_eval() -> BlueAxisEvaluator<'static> {
        BlueAxisEvaluator::from_maps(blues_blue_axis_maps()).expect("blues dataset is valid")
    }

    #[test]
    fn the_blues_dataset_is_valid_and_states_the_computed_deviations() {
        // The checks the evaluator of the blues dataset does not do per call.
        let checked = BlueAxisEvaluator::from_maps(blues_blue_axis_maps()).expect("blues dataset is valid");
        for map in blues_blue_axis_maps() {
            for alignment in map.alignments {
                let computed = match alignment.target {
                    BlueAxisTarget::TemperedCenter => 0.0,
                    BlueAxisTarget::Ratio { num, den } => {
                        dt_tuning::blue_axis::ratio_cents(num, den) - map.center_cents
                    }
                };
                assert_eq!(alignment.delta_cents.to_bits(), computed.to_bits(), "nGen {}", map.n_gen);
            }
            for t in [-1.0, -0.6, -0.474, 0.0, 0.1, 0.153, 0.445, 0.9, 1.0] {
                assert_eq!(
                    BLUES_BLUE_AXIS.delta_cents(map.n_gen, t).to_bits(),
                    checked.delta_cents(map.n_gen, t).to_bits()
                );
            }
        }
    }

    /// The normative tables from `Blue Axis.md`, restated independently:
    /// (n_gen, center_cents, [(position, Some((num, den)) or None for center)]).
    #[allow(clippy::type_complexity)]
    fn blues_alignment_expectations() -> [(i8, f64, [(f64, Option<(u32, u32)>); 6]); 3] {
        [
            (
                -5,
                300.0,
                [
                    (-1.0, Some((8, 7))),
                    (-0.474, Some((7, 6))),
                    (0.0, None),
                    (0.153, Some((6, 5))),
                    (0.445, Some((11, 9))),
                    (1.0, Some((81, 64))),
                ],
            ),
            (
                -4,
                1000.0,
                [
                    (-1.0, Some((12, 7))),
                    (-0.474, Some((7, 4))),
                    (0.0, None),
                    (0.153, Some((9, 5))),
                    (0.445, Some((11, 6))),
                    (1.0, Some((243, 128))),
                ],
            ),
            (
                4,
                600.0,
                [
                    (-1.0, Some((10, 7))),
                    (-0.474, Some((7, 5))),
                    (0.0, None),
                    (0.153, Some((7, 5))),
                    (0.445, Some((11, 8))),
                    (1.0, Some((15, 11))),
                ],
            ),
        ]
    }

    #[test]
    fn blue_axis_alignment_points_are_exact_ji() {
        let eval = blues_eval();
        for (n_gen, center, points) in blues_alignment_expectations() {
            for (t, ratio) in points {
                let expected = match ratio {
                    Some((num, den)) => 1200.0 * (num as f64 / den as f64).log2() - center,
                    None => 0.0,
                };
                let got = eval.delta_cents(n_gen, t);
                assert!(
                    (got - expected).abs() < 1e-9,
                    "class {n_gen} at t={t}: got {got}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn blue_axis_center_is_bit_exact_zero_for_every_blue_class() {
        let eval = blues_eval();
        for n_gen in BLUE_CLASSES {
            assert_eq!(eval.delta_cents(n_gen, 0.0), 0.0, "class {n_gen}");
        }
    }

    #[test]
    fn blue_axis_non_blue_classes_are_exact_zero_at_every_position() {
        // Check every other note-class, including Ri (+7), which stays
        // unbent even when it coincides in pitch with Me at Center.
        let eval = blues_eval();
        for n_gen in -18i8..=17 {
            if BLUE_CLASSES.contains(&n_gen) {
                continue;
            }
            for t in [-1.0, -0.474, -0.3, 0.0, 0.153, 0.31, 0.445, 0.7, 1.0] {
                assert_eq!(eval.delta_cents(n_gen, t), 0.0, "class {n_gen} at t={t}");
            }
        }
    }

    #[test]
    fn blue_axis_clamps_outside_the_axis_range() {
        let eval = blues_eval();
        for n_gen in BLUE_CLASSES {
            assert_eq!(
                eval.delta_cents(n_gen, -2.5),
                eval.delta_cents(n_gen, -1.0),
                "class {n_gen} far-left clamp"
            );
            assert_eq!(
                eval.delta_cents(n_gen, 3.0),
                eval.delta_cents(n_gen, 1.0),
                "class {n_gen} far-right clamp"
            );
        }
    }

    #[test]
    fn blue_axis_fi_reaches_7_5_at_both_left_and_near_right() {
        let eval = blues_eval();
        let left = eval.delta_cents(4, -0.474);
        let near_right = eval.delta_cents(4, 0.153);
        assert_eq!(left, near_right, "Fi's direction-reversing 7/5 landings");
        let expected = 1200.0 * (7.0f64 / 5.0).log2() - 600.0;
        assert!((left - expected).abs() < 1e-9, "Fi 7/5 delta was {left}");
        // Far Left (10/7) mirrors Left (7/5) around the 600 ¢ center, because
        // (10/7)·(7/5) = 2 exactly.
        let far_left = eval.delta_cents(4, -1.0);
        assert!(
            (far_left + left).abs() < 1e-9,
            "Fi ±17.488 mirror: {far_left} vs {left}"
        );
    }

    #[test]
    fn blue_axis_me_te_stay_a_just_fifth_apart_at_alignment_points() {
        let eval = blues_eval();
        let just_fifth = 1200.0 * 1.5f64.log2();
        for t in BLUE_ALIGNMENT_POSITIONS {
            let gap = (1000.0 + eval.delta_cents(-4, t)) - (300.0 + eval.delta_cents(-5, t));
            if t == 0.0 {
                assert_eq!(gap, 700.0, "center gap is the tempered fifth exactly");
            } else {
                assert!(
                    (gap - just_fifth).abs() < 1e-9,
                    "gap at t={t} was {gap}, expected {just_fifth}"
                );
            }
        }
    }

    #[test]
    fn blue_axis_me_te_gap_breathes_at_most_about_two_cents_between_points() {
        // Piecewise-linear interpolation keeps Δ(Te) − Δ(Me) constant between
        // non-center alignment points and dips to the tempered fifth only
        // through center; the accepted breathing is ≤ ~2 cents (D-BA3).
        let eval = blues_eval();
        let just_fifth = 1200.0 * 1.5f64.log2();
        let mut max_dev = 0.0f64;
        for i in 0..=2000 {
            let t = -1.0 + i as f64 * 0.001;
            let gap = (1000.0 + eval.delta_cents(-4, t)) - (300.0 + eval.delta_cents(-5, t));
            max_dev = max_dev.max((gap - just_fifth).abs());
        }
        assert!(
            max_dev < 1.956,
            "Me–Te gap breathing was {max_dev} cents, beyond the accepted ~2"
        );
        assert!(
            max_dev > 1.9,
            "expected the tempered dip through center to approach 1.955 cents, was {max_dev}"
        );
    }

    #[test]
    fn blue_axis_segments_interpolate_linearly_in_cents() {
        let eval = blues_eval();
        for (n_gen, _, points) in blues_alignment_expectations() {
            for pair in points.windows(2) {
                let (p0, p1) = (pair[0].0, pair[1].0);
                let mid = (p0 + p1) / 2.0;
                let expected = (eval.delta_cents(n_gen, p0) + eval.delta_cents(n_gen, p1)) / 2.0;
                let got = eval.delta_cents(n_gen, mid);
                assert!(
                    (got - expected).abs() < 1e-9,
                    "class {n_gen} midpoint of [{p0}, {p1}]: got {got}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn blue_axis_alignment_positions_are_the_canonical_six() {
        // The one place a caller reads the positions, instead of copying the list.
        let positions = blues_blue_axis_alignment_positions();
        let expected = [-1.0f32, -0.474, 0.0, 0.153, 0.445, 1.0];
        assert_eq!(positions.len(), expected.len());
        for (got, want) in positions.iter().zip(expected.iter()) {
            assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
        }
        // All three blue classes share these positions by construction.
        for map in blues_blue_axis_maps() {
            let class_positions: Vec<f32> =
                map.alignments.iter().map(|a| a.position as f32).collect();
            assert_eq!(class_positions, positions, "class {} positions", map.n_gen);
        }
    }

    #[test]
    fn blue_notes_are_me_te_and_fi() {
        for n_gen in -17i16..=17 {
            assert_eq!(
                blues_blue_axis_is_blue_class(n_gen),
                matches!(n_gen, -5 | -4 | 4),
                "nGen {n_gen}"
            );
        }
    }

    #[test]
    fn blue_axis_fixture_matches_the_in_code_dataset() {
        // Contract row 8: the machine-readable fixture (ratios + positions,
        // not rounded cents) locks the in-code dataset against drift.
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/blue_axis_blues_dataset.json"
        ))
        .expect("fixture parses");
        let classes = fixture["classes"].as_array().expect("classes array");
        let maps = blues_blue_axis_maps();
        assert_eq!(classes.len(), maps.len(), "class count");
        for class in classes {
            let n_gen = class["n_gen"].as_i64().expect("n_gen") as i8;
            let map = maps
                .iter()
                .find(|m| m.n_gen == n_gen)
                .unwrap_or_else(|| panic!("fixture class {n_gen} missing from code"));
            assert_eq!(
                class["center_cents"].as_f64().expect("center"),
                map.center_cents,
                "center for class {n_gen}"
            );
            let alignments = class["alignments"].as_array().expect("alignments");
            assert_eq!(
                alignments.len(),
                map.alignments.len(),
                "class {n_gen} count"
            );
            for (a_json, a_code) in alignments.iter().zip(map.alignments.iter()) {
                assert_eq!(
                    a_json["position"].as_f64().expect("position"),
                    a_code.position,
                    "class {n_gen} position"
                );
                match a_code.target {
                    BlueAxisTarget::TemperedCenter => {
                        assert_eq!(
                            a_json["tempered_center"].as_bool(),
                            Some(true),
                            "class {n_gen} at {} should be tempered center",
                            a_code.position
                        );
                    }
                    BlueAxisTarget::Ratio { num, den } => {
                        let ratio = a_json["ratio"].as_array().expect("ratio pair");
                        assert_eq!(ratio[0].as_u64(), Some(num as u64));
                        assert_eq!(ratio[1].as_u64(), Some(den as u64));
                    }
                }
            }
        }
    }

    // --- Blue Axis: engine state + per-voice application (contract rows 3, 4)

    /// A silent-body 12-TET test engine: syntonic temperament at exactly
    /// 700/1200 with reference 440 and Tone Diamond (0,0), so DTf0 yields pure
    /// regular-tempered cents and the Blue Axis JI alignment is exact. Its
    /// sound states that it has no body (`(none)`), so no body file is needed.
    fn tempered_engine() -> ModalEngine {
        let mut sound = a_sound();
        sound.body.model = "(none)".into();
        ModalEngine::from_parts(vec![syntonic()], Vec::new(), vec![sound])
            .expect("tempered test engine")
    }

    /// First jkArray note index for a `(j, k)` coordinate.
    fn note_for(j: i16, k: i16) -> u16 {
        (0u16..1152)
            .find(|&n| dt_tuning::dtf0_jk_pair_2032(n) == Some((j, k)))
            .unwrap_or_else(|| panic!("no 2032 note for ({j}, {k})"))
    }

    /// The engine's tempered fundamental for `(j, k)` under `a_sound()`:
    /// 440 · 2^((j·1200 + k·700) / 1200).
    fn tempered_f0(j: i16, k: i16) -> f64 {
        440.0 * ((j as f64 * 1200.0 + k as f64 * 700.0) / 1200.0).exp2()
    }

    fn cents_between(a: f64, b: f64) -> f64 {
        (1200.0 * (a / b).log2()).abs()
    }

    #[test]
    fn blue_axis_bends_new_note_ons_with_frequency_exactness() {
        // Row 4 narrow oracle: per class, per octave, at all six alignment
        // positions, the sounding fundamental is tempered-center-plus-Δ.
        let expectations = blues_alignment_expectations();
        for (n_gen, center, points) in expectations {
            for j in [-1i16, 0, 1] {
                let note = note_for(j, n_gen as i16);
                for (t, ratio) in points {
                    let mut engine = tempered_engine();
                    engine.set_blue_axis(t as f32).expect("set blue axis");
                    engine.note_on_2032(note, 0.9).expect("note on");
                    let got = engine.core.voice_f0(0).expect("held voice") as f64;
                    let delta = match ratio {
                        Some((num, den)) => 1200.0 * (num as f64 / den as f64).log2() - center,
                        None => 0.0,
                    };
                    let expected = tempered_f0(j, n_gen as i16) * (delta / 1200.0).exp2();
                    let err = cents_between(got, expected);
                    assert!(
                        err < 1e-3,
                        "class {n_gen} octave j={j} at t={t}: {got} Hz vs {expected} Hz ({err} cents off)"
                    );
                }
            }
        }
    }

    #[test]
    fn blue_axis_retunes_sounding_voices_and_recenters_bit_exactly() {
        // "Hold the chord, move the axis": a held Te voice retunes in place,
        // and returning to center restores the tempered pitch bit-exactly.
        let mut engine = tempered_engine();
        let note = note_for(0, -4);
        engine.note_on_2032(note, 0.9).expect("note on");
        let at_center = engine.core.voice_f0(0).expect("held voice");
        assert!(cents_between(at_center as f64, tempered_f0(0, -4)) < 1e-3);

        engine.set_blue_axis(-0.474).expect("axis to Left");
        let bent = engine.core.voice_f0(0).expect("held voice");
        let expected =
            tempered_f0(0, -4) * ((1200.0 * (7.0f64 / 4.0).log2() - 1000.0) / 1200.0).exp2();
        assert!(
            cents_between(bent as f64, expected) < 1e-3,
            "Left-position Te was {bent} Hz, expected {expected} Hz"
        );
        assert_ne!(bent, at_center, "the held voice must actually move");

        engine.set_blue_axis(0.0).expect("axis back to center");
        let recentered = engine.core.voice_f0(0).expect("held voice");
        assert_eq!(recentered, at_center, "center restore must be bit-exact");
    }

    #[test]
    fn blue_axis_bends_all_octaves_of_a_blue_class() {
        let mut engine = tempered_engine();
        let low = note_for(-1, -5);
        let high = note_for(1, -5);
        engine.note_on_2032(low, 0.9).expect("low Me");
        engine.note_on_2032(high, 0.9).expect("high Me");
        engine.set_blue_axis(1.0).expect("axis Far Right");
        let delta = 1200.0 * (81.0f64 / 64.0).log2() - 300.0;
        for (idx, j) in [(0usize, -1i16), (1usize, 1i16)] {
            let got = engine.core.voice_f0(idx).expect("held voice") as f64;
            let expected = tempered_f0(j, -5) * (delta / 1200.0).exp2();
            assert!(
                cents_between(got, expected) < 1e-3,
                "octave j={j}: {got} vs {expected}"
            );
        }
    }

    #[test]
    fn blue_axis_leaves_non_blue_voices_bit_identical() {
        // Diatonic invariance at the engine level: held voices of the
        // diatonic seven (and Le, Di, Ri) never move, and new note-ons are
        // identical to an axis-0 engine's, at every axis position.
        let non_blue: [i16; 10] = [-6, -3, -2, -1, 0, 1, 2, 3, 5, 7];
        let mut moved = tempered_engine();
        let mut still = tempered_engine();
        for &k in &non_blue {
            let note = note_for(0, k);
            moved.note_on_2032(note, 0.9).expect("note on");
            still.note_on_2032(note, 0.9).expect("note on");
        }
        let before: Vec<f32> = (0..non_blue.len())
            .map(|i| moved.core.voice_f0(i).expect("held"))
            .collect();
        for t in [-1.0, -0.474, 0.153, 0.445, 0.7, 1.0] {
            moved.set_blue_axis(t).expect("axis move");
            for (i, &f0) in before.iter().enumerate() {
                assert_eq!(
                    moved.core.voice_f0(i).expect("held"),
                    f0,
                    "held non-blue voice k={} moved at t={t}",
                    non_blue[i]
                );
            }
        }
        for (i, &k) in non_blue.iter().enumerate() {
            assert_eq!(
                moved.core.voice_f0(i).expect("held"),
                still.core.voice_f0(i).expect("held"),
                "k={k} diverged from the axis-0 engine"
            );
        }
    }

    #[test]
    fn blue_axis_default_is_behavior_neutral_and_setter_validates() {
        // Row 3: default 0.0 is proven behavior-neutral (bit-identical
        // renders), out-of-range clamps, and non-finite input is rejected —
        // mirroring the existing live-parameter validation.
        let mut untouched = real_engine();
        let mut zeroed = real_engine();
        untouched
            .set_instrument("Harpsichord")
            .expect("known instrument");
        zeroed
            .set_instrument("Harpsichord")
            .expect("known instrument");
        zeroed.set_blue_axis(0.8).expect("axis out");
        zeroed.set_blue_axis(0.0).expect("axis home");
        let a = render_note(&mut untouched, 50);
        let b = render_note(&mut zeroed, 50);
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, b.1);

        let mut engine = tempered_engine();
        engine.set_blue_axis(1.0).expect("the upper limit is accepted");
        assert_eq!(engine.blue_axis().expect("get"), 1.0);
        assert!(matches!(
            engine.set_blue_axis(7.5),
            Err(MeloSoundError::LiveParameterOutOfRange { path: "blue.axis", value, min, max })
                if value == 7.5 && min == -1.0 && max == 1.0
        ));
        assert_eq!(engine.blue_axis().expect("get"), 1.0, "a refused value changes nothing");
        engine.set_blue_axis(-1.0).expect("the lower limit is accepted");
        assert!(matches!(
            engine.set_blue_axis(-3.0),
            Err(MeloSoundError::LiveParameterOutOfRange { path: "blue.axis", value, .. }) if value == -3.0
        ));
        assert_eq!(engine.blue_axis().expect("get"), -1.0);
        assert!(matches!(
            engine.set_blue_axis(f32::NAN),
            Err(MeloSoundError::NotFinite { path: "blue.axis" })
        ));
        assert!(engine.set_blue_axis(f32::INFINITY).is_err());
        assert_eq!(
            engine.blue_axis().expect("get"),
            -1.0,
            "rejected input must not stick"
        );
    }

    #[test]
    fn blue_axis_render_of_diatonic_material_is_bit_identical_under_sweep() {
        // Automated sensory evidence (b): an axis-swept render of
        // diatonic-only material — including mid-note sweeps that trigger the
        // live-retune path — is bit-identical to the axis-0 render.
        let mut swept = real_engine();
        let mut still = real_engine();
        for engine in [&mut swept, &mut still] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            for k in [-2i16, 2, -1] {
                // Do, Mi, So
                engine.note_on_2032(note_for(0, k), 0.9).expect("note on");
            }
        }
        let render = |engine: &mut ModalEngine| {
            let mut left = vec![0.0f32; 2048];
            let mut right = vec![0.0f32; 2048];
            engine.render(&mut left, &mut right);
            (left, right)
        };
        for t in [None, Some(-0.474f32), Some(0.445), Some(0.0)] {
            if let Some(t) = t {
                swept.set_blue_axis(t).expect("axis move");
            }
            let a = render(&mut swept);
            let b = render(&mut still);
            assert_eq!(a.0, b.0, "left channel diverged at t={t:?}");
            assert_eq!(a.1, b.1, "right channel diverged at t={t:?}");
        }
    }

    #[test]
    fn blue_axis_rendered_voicings_land_on_the_alignment_targets() {
        // Automated sensory evidence (a): render held voicings at each of the
        // six alignment positions and verify the blue note's fundamental lands
        // at tempered-center-plus-Δ within ±0.5 cents, measured from audio.
        // Scenario 1: the blues tonic Do–Mi–So with Te (measure Te).
        // Scenario 2: the subdominant Fa–La–Do with Me (measure Me).
        // Scenario 3: Fi against a Do drone (measure Fi; its 7/5 landings at
        // −0.474 and +0.153 must measure identical).
        let sr = 48_000.0f32;
        let scenarios: [(&str, Vec<(i16, i16, f32)>, (i16, i16)); 3] = [
            (
                "blues tonic Do–Mi–So with Te",
                vec![(1, -2, 0.5), (0, 2, 0.5), (0, -1, 0.5), (1, -4, 0.9)],
                (1, -4),
            ),
            (
                "subdominant Fa–La–Do with Me",
                vec![(0, -3, 0.5), (0, 1, 0.5), (1, -2, 0.5), (1, -5, 0.9)],
                (1, -5),
            ),
            (
                "Fi against a Do drone",
                vec![(0, -2, 0.5), (-1, 4, 0.9)],
                (-1, 4),
            ),
        ];
        let expectations = blues_alignment_expectations();
        for (label, voicing, (tj, tk)) in scenarios {
            let (_, center, points) = expectations
                .iter()
                .find(|(n_gen, _, _)| *n_gen == tk as i8)
                .expect("blue class expectations");
            let mut fi_landings = Vec::new();
            for (t, ratio) in points {
                let mut engine = tempered_engine();
                engine.set_blue_axis(*t as f32).expect("set axis");
                for &(j, k, vel) in &voicing {
                    engine.note_on_2032(note_for(j, k), vel).expect("note on");
                }
                // Skip the strike transient, then measure a clean 0.75 s of
                // the held tone (leakage from the attack biases the peak).
                let mut skip_l = vec![0.0f32; 12_000];
                let mut skip_r = vec![0.0f32; 12_000];
                engine.render(&mut skip_l, &mut skip_r);
                let mut left = vec![0.0f32; 36_000];
                let mut right = vec![0.0f32; 36_000];
                engine.render(&mut left, &mut right);
                let delta = match ratio {
                    Some((num, den)) => 1200.0 * (*num as f64 / *den as f64).log2() - center,
                    None => 0.0,
                };
                let expected = tempered_f0(tj, tk) * (delta / 1200.0).exp2();
                let measured = measured_peak_hz(&left, sr, expected, 50.0);
                let err = cents_between(measured, expected);
                assert!(
                    err < 0.5,
                    "{label} at t={t}: measured {measured} Hz, expected {expected} Hz ({err} cents off)"
                );
                if tk == 4 && (*t == -0.474 || *t == 0.153) {
                    fi_landings.push(measured);
                }
            }
            if tk == 4 {
                assert_eq!(fi_landings.len(), 2);
                let reversal = cents_between(fi_landings[0], fi_landings[1]);
                assert!(
                    reversal < 0.1,
                    "Fi must measure the same 7/5 pitch at Left and Near Right, was {reversal} cents apart"
                );
            }
        }
    }

    /// Total Goertzel power of `samples` at `freq_hz`.
    fn goertzel_power(samples: &[f32], sr: f32, freq_hz: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * freq_hz / sr as f64;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0);
        for &x in samples {
            let s0 = x as f64 + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        s1 * s1 + s2 * s2 - coeff * s1 * s2
    }

    /// The strongest frequency near `guess_hz` (± `span_cents`), by a coarse
    /// Goertzel scan refined to a 0.02-cent grid.
    fn measured_peak_hz(samples: &[f32], sr: f32, guess_hz: f64, span_cents: f64) -> f64 {
        let mut best = (f64::NEG_INFINITY, guess_hz);
        let scan = |center: f64, span: f64, step: f64, best: &mut (f64, f64)| {
            let mut c = -span;
            while c <= span {
                let hz = center * (c / 1200.0).exp2();
                let p = goertzel_power(samples, sr, hz);
                if p > best.0 {
                    *best = (p, hz);
                }
                c += step;
            }
        };
        scan(guess_hz, span_cents, 0.5, &mut best);
        let coarse = best.1;
        best.0 = f64::NEG_INFINITY;
        scan(coarse, 1.0, 0.02, &mut best);
        best.1
    }

    #[test]
    fn blue_axis_mid_note_bend_is_audible_in_the_rendered_signal() {
        // Automated sensory evidence (a)+(c): start a held Te at center, move
        // the axis to the Left alignment (Kubik's 7/4) mid-note, and measure
        // the rendered fundamental before and after.
        let mut engine = tempered_engine();
        let note = note_for(2, -4); // Te, sounding near 349 Hz under a_sound()
        engine.note_on_2032(note, 0.9).expect("note on");
        let sr = 48_000.0f32;
        fn window(engine: &mut ModalEngine) -> Vec<f32> {
            let mut left = vec![0.0f32; 48_000];
            let mut right = vec![0.0f32; 48_000];
            engine.render(&mut left, &mut right);
            left
        }
        let centered = window(&mut engine);
        engine.set_blue_axis(-0.474).expect("axis to Left");
        let bent = window(&mut engine);

        let expected_center = tempered_f0(2, -4);
        let delta = 1200.0 * (7.0f64 / 4.0).log2() - 1000.0; // −31.174 cents
        let expected_bent = expected_center * (delta / 1200.0).exp2();

        let energy: f64 = bent.iter().map(|x| (*x as f64) * (*x as f64)).sum();
        assert!(energy > 0.0, "the held voice must still be sounding");

        let measured_center = measured_peak_hz(&centered, sr, expected_center, 60.0);
        let measured_bent = measured_peak_hz(&bent, sr, expected_bent, 60.0);
        let center_err = cents_between(measured_center, expected_center);
        let bent_err = cents_between(measured_bent, expected_bent);
        assert!(
            center_err < 0.5,
            "centered fundamental measured {measured_center} Hz, expected {expected_center} Hz ({center_err} cents off)"
        );
        assert!(
            bent_err < 0.5,
            "bent fundamental measured {measured_bent} Hz, expected {expected_bent} Hz ({bent_err} cents off)"
        );
        let shift = 1200.0 * (measured_bent / measured_center).log2();
        assert!(
            (shift - delta).abs() < 0.5,
            "mid-note shift measured {shift} cents, expected {delta}"
        );
    }

    #[test]
    fn blue_axis_note_on_report_stays_pure_dtf0() {
        // The Dtf0Output returned by note_on_2032 is the faithful 2032 DTf0
        // trace (API-007); the Blue Axis deviation applies at the voice layer
        // on top of it. This locks that seam.
        let mut engine = tempered_engine();
        engine.set_blue_axis(-1.0).expect("axis Far Left");
        let note = note_for(0, -4);
        let out = engine.note_on_2032(note, 0.9).expect("note on");
        assert!(
            cents_between(out.f0_hz, tempered_f0(0, -4)) < 1e-9,
            "Dtf0Output must stay the pure DTf0 result"
        );
        let sounding = engine.core.voice_f0(0).expect("held voice") as f64;
        let delta = 1200.0 * (12.0f64 / 7.0).log2() - 1000.0;
        assert!(
            cents_between(sounding, out.f0_hz * (delta / 1200.0).exp2()) < 1e-3,
            "the sounding voice carries the Blue Axis deviation"
        );
        // The note's stated pitch is the reply's, without the bend.
        let stated = engine.note_frequency(0, -4).expect("note frequency");
        assert_eq!(stated.to_bits(), out.f0_hz.to_bits(), "note_frequency is the reply's f0_hz");
        assert_ne!(stated, sounding, "the voice sounds at the bent frequency");
    }

    #[test]
    fn melo_sound_to_string_preserves_spdx_rights_metadata() {
        let mut snd = a_sound();
        let rights = Rights::new("2026 Jim Plamondon <jim@MeloPresto.com>", "CC-BY-4.0");
        snd.meta.rights = Some(rights.clone());

        let json = melo_sound_to_string(&snd).expect("write MeloPresto Sound JSON");

        let encoded = serde_json::to_value(&snd).expect("sound serialization");
        assert_eq!(encoded["melosound_version"], snd.melo_sound_version);
        assert!(encoded.get("melo_sound_version").is_none());
        assert!(json.ends_with('\n'));
        assert!(json.contains("\"SPDX-FileCopyrightText\""));
        assert!(json.contains("\"SPDX-License-Identifier\""));
        assert!(json.contains("\"CC-BY-4.0\""));
        assert!(json.contains("\"expression\""));

        let parsed = read_melo_sound_str(&json).expect("read written MeloPresto Sound JSON");
        assert_eq!(parsed.melo_sound_version, "0.1");
        assert_eq!(parsed.meta.rights, Some(rights));
        assert_eq!(parsed.expression, snd.expression);
    }

    #[test]
    fn the_library_has_the_temperament_and_body_the_known_good_sound_names() {
        let lib_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library");
        let text = std::fs::read_to_string(format!("{lib_dir}/sounds/harpsichord.melosound"))
            .expect("read bundled Harpsichord file");
        let snd = read_melo_sound_str(&text).expect("bundled Harpsichord MeloPresto Sound");

        validate_melo_sound(&snd).expect("standalone validation");
        let mut engine = real_engine();
        engine.set_live_melo_sound_json(&text).expect("the library has its temperament and body");

        let mut missing = snd.clone();
        missing.tuning.temperament = "no-such-temperament".into();
        missing.body.model = "NO SUCH BODY".into();
        let refused = ModalEngine::from_parts(
            vec![load_temp("syntonic")],
            Vec::new(),
            vec![snd.clone(), missing.clone()],
        );
        assert!(matches!(
            refused,
            Err(MeloSoundError::UnknownBody { ref path, ref name, live_sound: false })
                if path == "sounds[0].body.model" && name == "HARP"
        ));
        missing.body.model = "(none)".into();
        let refused = ModalEngine::from_parts(vec![load_temp("syntonic")], Vec::new(), vec![missing]);
        assert!(matches!(
            refused,
            Err(MeloSoundError::UnknownTemperament { ref path, ref name, live_sound: false })
                if path == "sounds[0].tuning.temperament" && name == "no-such-temperament"
        ));
    }

    #[test]
    fn a_prepared_instrument_takes_the_body_its_sound_names_or_none_when_it_states_none() {
        let engine = real_engine();
        let mut sound = engine.sounds.get("Harpsichord").expect("Harpsichord").clone();
        let harp = engine.bodies.get("HARP").expect("HARP");
        let cello = engine.bodies.get("CELLO").expect("CELLO");
        let hz = |modes: &[ResonatorMode]| modes.iter().map(|m| m.freq_hz).collect::<Vec<_>>();
        let prepared = prepare_instrument(&sound, Some(harp)).expect("its body");
        assert_eq!(hz(&prepared.body_modes), hz(&body_modes(harp)));
        assert!(!prepared.body_modes.is_empty());
        for wrong in [None, Some(cello)] {
            assert!(matches!(
                prepare_instrument(&sound, wrong),
                Err(MeloSoundError::UnknownBody { ref path, ref name, .. })
                    if path == "body.model" && name == "HARP"
            ));
        }
        sound.body.model = "(none)".into();
        for any in [None, Some(cello)] {
            assert!(prepare_instrument(&sound, any).expect("no body").body_modes.is_empty());
        }
    }

    #[test]
    fn reports_expected_melo_sound_validation_diagnostics() {
        let mut snd = a_sound();
        snd.meta.name.clear();
        snd.tuning.temperament.clear();
        snd.body.model.clear();
        snd.tuning.period_cents = f32::NAN;
        snd.tuning.prime_limit = 9;
        snd.tuning.tone_diamond = ToneDiamond::new(10.0, 90.0);
        snd.exciter.type_id = 5.0;
        snd.global.volume = 2.0;

        let diagnostics =
            validate_melo_sound(&snd).expect_err("broken MeloPresto Sound is invalid");
        let fault = |path: &str| {
            diagnostics.iter().find(|d| d.path == path).map(|d| d.fault.clone())
        };

        assert_eq!(fault("meta.name"), Some(MeloSoundFault::Missing));
        assert_eq!(
            fault("tuning.prime_limit"),
            Some(MeloSoundFault::PrimeLimitOutOfRange { value: 9, min: 0, max: 2 })
        );
        assert_eq!(
            fault("tuning.tone_diamond.x"),
            Some(MeloSoundFault::ToneDiamondOutOfRange { value: 10.0, min: 45.0, max: 55.0 })
        );
        assert_eq!(
            fault("global.volume"),
            Some(MeloSoundFault::OutOfRange { value: 2.0, min: 0.0, max: 1.0 })
        );
        let volume = diagnostics.iter().find(|d| d.path == "global.volume").unwrap();
        assert_eq!(volume.to_string(), "volume must be between 0 and 1");
    }

    #[test]
    fn a_sound_that_leaves_an_envelope_out_is_refused() {
        let mut snd = a_sound();
        snd.exciter.noise = Adsr4 { attack: 0.0, decay: 0.0, sustain: 0.0, release: 0.0 };
        let diagnostics = validate_melo_sound(&snd).expect_err("an all-zero envelope states nothing");
        assert!(diagnostics
            .iter()
            .any(|d| d.path == "exciter.noise" && d.fault == MeloSoundFault::EnvelopeMissing));
    }

    #[test]
    fn the_sample_rate_range_is_named_and_carried_by_the_refusal() {
        let mut engine = real_engine();
        assert!(matches!(
            engine.set_sample_rate(SAMPLE_RATE_MIN_HZ - 1.0),
            Err(MeloSoundError::SampleRateOutOfRange { min, max, .. })
                if min == SAMPLE_RATE_MIN_HZ && max == SAMPLE_RATE_MAX_HZ
        ));
        engine.set_sample_rate(SAMPLE_RATE_MAX_HZ).expect("the limit is accepted");
    }

    #[test]
    fn a_number_written_as_a_2032_list_is_refused_with_its_path() {
        let text = melo_sound_to_string(&a_sound()).expect("writes");
        let mut value: Value = serde_json::from_str(&text).expect("JSON");
        value["resonator"]["decay"] = serde_json::json!([111, 1]);
        assert!(matches!(
            read_melo_sound_str(&value.to_string()),
            Err(MeloSoundError::NumberWrittenAsList { ref path }) if path == "resonator.decay"
        ));
        value["resonator"]["decay"] = serde_json::json!(111);
        read_melo_sound_str(&value.to_string()).expect("a number is read");
    }

    #[test]
    fn each_exciter_mode_is_read_in_one_spelling() {
        let mut engine = real_engine();
        engine.set_instrument("Harpsichord").expect("known instrument");
        for mode in ["impact", "continuous", "mic"] {
            engine.set_exciter_mode(mode).expect("the one spelling");
            assert_eq!(engine.exciter_mode().expect("mode"), mode);
        }
        for other in ["imp", "bow", "live", "0", "1", "2", "Impact", " mic"] {
            assert!(matches!(
                engine.set_exciter_mode(other),
                Err(MeloSoundError::UnknownExciterMode { ref text }) if text == other
            ));
            assert_eq!(engine.exciter_mode().expect("mode"), "mic");
        }
    }

    #[test]
    fn diagnostic_sentences_state_the_ranges_of_the_live_parameters() {
        let mut snd = a_sound();
        snd.tuning.period_cents = 5000.0;
        snd.tuning.reference_tone = 1.0;
        snd.tuning.generator_cents = -1.0;
        snd.tuning.prime_limit = 9;
        snd.tuning.tone_diamond = ToneDiamond::new(50.0, 120.0);
        snd.fx.vibrato.attack = 9000.0;
        snd.expression.vibrato_intensity.depth_max = 1.0;
        snd.expression.tremolo_intensity.rate_max_hz = 99.0;
        snd.expression.arousal.master_gain_db_max = 99.0;
        let diagnostics = validate_melo_sound(&snd).expect_err("invalid");
        let sentence = |path: &str| {
            diagnostics.iter().find(|d| d.path == path).map(|d| d.message.clone()).unwrap()
        };
        assert_eq!(sentence("tuning.period_cents"), "period cents must be between 1 and 2400");
        assert_eq!(sentence("tuning.reference_tone"), "reference tone must be between 20 and 4000 Hz");
        assert_eq!(sentence("tuning.generator_cents"), "generator cents must be between 0 and 2000");
        assert_eq!(sentence("tuning.prime_limit"), "prime limit must be 0, 1, or 2");
        assert_eq!(sentence("tuning.tone_diamond.y"), "Tone Diamond y must be between -100 and 100");
        assert_eq!(sentence("fx.vibrato.attack"), "vibrato attack must be between 0 and 5000 ms");
        assert_eq!(
            sentence("expression.vibrato_intensity.depth_max"),
            "expression.vibrato_intensity.depth_max must lie within the vibrato amount range, 0 to 0.03"
        );
        assert_eq!(
            sentence("expression.tremolo_intensity.rate_max_hz"),
            "expression.tremolo_intensity.rate_max_hz must be between 0.5 and 14 Hz"
        );
        assert_eq!(
            sentence("expression.arousal.master_gain_db_max"),
            "expression.arousal.master_gain_db_max must be between -24 and 24 dB"
        );
        assert_eq!(
            MeloSoundError::PrimeLimitOutOfRange { path: TUNING_PRIME_LIMIT.id, value: 9.0, min: 0.0, max: 2.0 }
                .to_string(),
            "tuning.prime_limit must be 0, 1, or 2"
        );
    }

    #[test]
    fn a_sound_states_its_reference_pitch() {
        // A sound states every parameter: a Reference Pitch of zero is not a
        // way to leave the pitch out.
        for value in [0.0_f32, -1.0, f32::NAN, f32::INFINITY] {
            let mut snd = a_sound();
            snd.tuning.reference_tone = value;
            let diagnostics = validate_melo_sound(&snd).expect_err("a sound without a Reference Pitch is invalid");
            assert!(
                diagnostics.iter().any(|d| matches!(d.fault, MeloSoundFault::OutOfRange { .. })
                    && d.path == "tuning.reference_tone"),
                "{value}: {diagnostics:?}"
            );
        }
        let mut snd = a_sound();
        snd.tuning.reference_tone = 440.0;
        let diagnostics = validate_melo_sound(&snd).err().unwrap_or_default();
        assert!(diagnostics.iter().all(|d| d.path != "tuning.reference_tone"), "{diagnostics:?}");
    }

    #[test]
    fn a_sound_file_states_a_tuning_the_live_controls_can_reach() {
        // One range for each tuning number: the file check and the live
        // control read the same live-parameter row (owner decision 2026-11-19).
        let refused = |edit: &dyn Fn(&mut MeloSound), path: &str| {
            let mut snd = a_sound();
            edit(&mut snd);
            let diagnostics = validate_melo_sound(&snd).err().unwrap_or_default();
            diagnostics
                .iter()
                .any(|d| matches!(d.fault, MeloSoundFault::OutOfRange { .. }) && d.path == path)
        };
        for (value, expected) in [
            (TUNING_PERIOD_CENTS.min, false),
            (TUNING_PERIOD_CENTS.max, false),
            (TUNING_PERIOD_CENTS.min - 0.5, true),
            (TUNING_PERIOD_CENTS.max + 0.5, true),
            (f32::NAN, true),
        ] {
            assert_eq!(refused(&|snd| snd.tuning.period_cents = value, "tuning.period_cents"), expected, "period {value}");
        }
        for (value, expected) in [
            (TUNING_REFERENCE_TONE.min, false),
            (TUNING_REFERENCE_TONE.max, false),
            (TUNING_REFERENCE_TONE.min - 0.5, true),
            (TUNING_REFERENCE_TONE.max + 0.5, true),
        ] {
            assert_eq!(refused(&|snd| snd.tuning.reference_tone = value, "tuning.reference_tone"), expected, "reference {value}");
        }
        for (value, expected) in [
            (TUNING_GENERATOR_CENTS.min, false),
            (TUNING_GENERATOR_CENTS.max, false),
            (TUNING_GENERATOR_CENTS.min - 0.5, true),
            (TUNING_GENERATOR_CENTS.max + 0.5, true),
        ] {
            assert_eq!(refused(&|snd| snd.tuning.generator_cents = value, "tuning.generator_cents"), expected, "generator {value}");
        }
        // The same numbers are the limits of a tuning applied whole.
        assert_eq!((TUNING_PERIOD_CENTS.min, TUNING_PERIOD_CENTS.max), (1.0, 2400.0));
        assert_eq!((TUNING_REFERENCE_TONE.min, TUNING_REFERENCE_TONE.max), (20.0, 4000.0));
    }

    #[test]
    fn no_reference_pitch_is_substituted_for_a_sound_that_states_none() {
        let mut tuning = a_sound().tuning;
        tuning.reference_tone = 0.0;
        assert_eq!(
            tuning.dt_tuning().unwrap_err().detail(),
            "reference frequency must be finite and positive"
        );
        tuning.reference_tone = 293.66;
        assert_eq!(tuning.dt_tuning().unwrap().reference_tone_hz(), f64::from(293.66_f32));
    }

    #[test]
    fn tone_diamond_midline_matches_old_x_percent_reading() {
        let p = ToneDiamond::new(100.0, 0.0);
        let c = p.controls();
        assert!((c.lambda - 1.0).abs() < 1e-6);
        assert!((c.gamma - 0.0).abs() < 1e-6);

        let p = ToneDiamond::new(0.0, 0.0);
        let c = p.controls();
        assert!((c.lambda - 0.0).abs() < 1e-6);
        assert!((c.gamma - 0.0).abs() < 1e-6);
    }

    #[test]
    fn tone_diamond_off_midline_reduces_lambda_by_half_abs_y() {
        // 2032 Harpsichord preset: X is not lambda. The ToneDiamond patcher computes:
        // lambda = (51.798561 - abs(-43) * 0.5) * 0.01 ~= 0.303.
        let p = ToneDiamond::new(51.798561, -43.0);
        let c = p.controls();
        assert!(
            (c.lambda - 0.3029856).abs() < 1e-6,
            "lambda was {}",
            c.lambda
        );
        assert!((c.gamma + 0.43).abs() < 1e-6, "gamma was {}", c.gamma);
        assert!(
            (c.lambda - 0.5179856).abs() > 0.20,
            "must not regress to X/100"
        );
    }

    #[test]
    fn tone_diamond_clamps_to_2032_diamond_bounds() {
        let p = ToneDiamond::new(0.0, 98.0).clamped();
        assert!((p.x - 49.0).abs() < 1e-6);
        assert!((p.y - 98.0).abs() < 1e-6);

        let c = ToneDiamond::new(0.0, 98.0).controls();
        assert!((c.lambda - 0.0).abs() < 1e-6);
        assert!((c.gamma - 0.98).abs() < 1e-6);
    }

    #[test]
    #[ignore = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored"]
    fn dtf0_reference_fixture_loads_and_declares_derived_vectors() {
        let fixture = load_dtf0_fixture();
        assert_eq!(fixture.schema, "2032-dtf0-reference-vectors/v1");
        assert!(fixture.tolerances.rust_js_parity_relative <= 1.0e-9);
        assert!(fixture.tolerances.match_to_2032_cents <= 0.1);
        assert_eq!(
            fixture.missing_ji_notes.status,
            "none_found_for_chosen_vectors"
        );
        assert!(fixture.vectors.len() >= 10);
        assert!(fixture
            .vectors
            .iter()
            .all(|v| v.source_kind == "derived" || v.source_kind == "captured"));
        assert!(
            fixture.vectors.iter().all(|v| v.source_kind == "derived"),
            "direct captured 2032 f0 vectors are not available in this fixture"
        );

        let mut temperaments = fixture
            .vectors
            .iter()
            .map(|v| v.input.temperament.as_str())
            .collect::<Vec<_>>();
        temperaments.sort_unstable();
        temperaments.dedup();
        assert!(temperaments.len() >= 3);

        let mut notes = fixture
            .vectors
            .iter()
            .map(|v| v.input.note)
            .collect::<Vec<_>>();
        notes.sort_unstable();
        notes.dedup();
        assert!(notes.len() >= 3);

        assert!(fixture
            .vectors
            .iter()
            .any(|v| v.input.tone_diamond.x == 0.0 && v.input.tone_diamond.y == 0.0));
        assert!(fixture
            .vectors
            .iter()
            .any(|v| v.input.tone_diamond.x == 100.0 && v.input.tone_diamond.y == 0.0));
        assert!(fixture.vectors.iter().any(|v| v.expected.gamma > 0.0));
        assert!(fixture.vectors.iter().any(|v| v.expected.gamma < 0.0));
        assert!(fixture.vectors.iter().any(|v| {
            v.name.contains("harpsichord")
                && (v.expected.lambda - 0.30298561).abs() < 1.0e-9
                && (v.expected.gamma + 0.43).abs() < 1.0e-9
        }));
        assert!(fixture
            .vectors
            .iter()
            .all(|v| v.input.generator_cents.is_finite()
                && v.input.period_cents.is_finite()
                && v.input.reference_tone.is_finite()
                && v.expected.f0_hz.is_finite()));
    }

    #[test]
    #[ignore = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored"]
    fn dtf0_reference_vectors_match_source_derived_fixture() {
        let fixture = load_dtf0_fixture();
        let mut maps = HashMap::new();
        for vector in &fixture.vectors {
            if !maps.contains_key(&vector.input.temperament) {
                let map = load_2032_ji_map(&vector.input.temperament);
                maps.insert(vector.input.temperament.clone(), map);
            }
        }

        for vector in &fixture.vectors {
            let out = dtf0_frequency(
                vector.input.note,
                &stated_tuning(
                    vector.input.generator_cents,
                    vector.input.period_cents,
                    vector.input.reference_tone,
                    vector.input.tone_diamond,
                ),
                maps.get(&vector.input.temperament).unwrap(),
            )
            .unwrap_or_else(|err| panic!("{} failed: {}", vector.name, err));

            assert!(
                (out.lambda - vector.expected.lambda).abs() < 5.0e-8,
                "{} lambda {} != {}",
                vector.name,
                out.lambda,
                vector.expected.lambda
            );
            assert!(
                (out.gamma - vector.expected.gamma).abs() < 5.0e-8,
                "{} gamma {} != {}",
                vector.name,
                out.gamma,
                vector.expected.gamma
            );
            assert!(
                (out.regular_cents - vector.expected.regular_cents).abs() < 1.0e-7,
                "{} regular cents {} != {}",
                vector.name,
                out.regular_cents,
                vector.expected.regular_cents
            );
            assert!(
                (out.cents_total - vector.expected.cents_total).abs() < 1.0e-6,
                "{} total cents {} != {}",
                vector.name,
                out.cents_total,
                vector.expected.cents_total
            );
            match vector.expected.ji_cents {
                Some(expected) => assert!(
                    (out.ji_cents.unwrap() - expected).abs() < 1.0e-7,
                    "{} JI cents mismatch",
                    vector.name
                ),
                None => assert!(out.ji_cents.is_none(), "{} should not use JI", vector.name),
            }
            let side = out.ji_side.map(Dtf0JiSide::as_str).unwrap_or("none");
            assert_eq!(side, vector.expected.ji_side, "{} JI side", vector.name);

            let rel = ((out.f0_hz - vector.expected.f0_hz) / vector.expected.f0_hz).abs();
            assert!(
                rel <= fixture.tolerances.rust_js_parity_relative,
                "{} f0 rel {} > {}",
                vector.name,
                rel,
                fixture.tolerances.rust_js_parity_relative
            );
            assert!(
                cents_delta(out.f0_hz, vector.expected.f0_hz) <= 1.0e-6,
                "{} derived f0 cents mismatch",
                vector.name
            );
        }
    }

    #[test]
    #[ignore = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored"]
    fn dtf0_gamma_zero_preserves_regular_temperament() {
        let fixture = load_dtf0_fixture();
        let vector = fixture
            .vectors
            .iter()
            .find(|v| v.expected.gamma == 0.0 && v.input.note == 74)
            .expect("regular gamma-zero vector");
        let map = load_2032_ji_map(&vector.input.temperament);
        let out = dtf0_frequency(
            vector.input.note,
            &stated_tuning(
                vector.input.generator_cents,
                vector.input.period_cents,
                vector.input.reference_tone,
                vector.input.tone_diamond,
            ),
            &map,
        )
        .unwrap();
        assert_eq!(out.ji_side, None);
        assert_eq!(out.ji_cents, None);
        assert!((out.cents_total - out.regular_cents).abs() < 1.0e-12);
    }

    #[test]
    #[ignore = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored"]
    fn dtf0_computed_syntonic_pitches_equal_the_tables_in_the_2032_app() {
        let shipped = load_2032_ji_map("Syntonic");
        let computed = syntonic().ji_map().expect("syntonic pitches");
        let mut compared = 0;
        for side in [Dtf0JiSide::Top, Dtf0JiSide::Bottom] {
            for (j, k) in shipped.stored_positions(side) {
                let stored = shipped.lookup(side, j, k).unwrap();
                let ours = computed.lookup(side, j, k).unwrap();
                assert!(
                    (ours - stored).abs() < 0.002,
                    "({j}, {k}) {side:?}: computed {ours}, 2032 {stored}"
                );
                compared += 1;
            }
        }
        assert!(compared >= 1152 + 1151);
    }

    #[test]
    #[ignore = "needs the private 2032 inputs: set MELO_PRIVATE_DTF0_FIXTURE and MELO_PRIVATE_2032_TEMPERAMENTS, then run with --ignored"]
    fn dtf0_positive_and_negative_gamma_select_bottom_and_top_ji() {
        let syntonic = load_2032_ji_map("Syntonic");
        assert!(syntonic.stored_positions(Dtf0JiSide::Top).len() >= 1151);
        assert!(syntonic.stored_positions(Dtf0JiSide::Bottom).len() >= 1151);

        let positive = dtf0_frequency(
            69,
            &stated_tuning(700.0, 1200.0, 440.0, ToneDiamond::new(50.0, 100.0)),
            &syntonic,
        )
        .unwrap();
        assert_eq!(positive.ji_side, Some(Dtf0JiSide::Bottom));
        assert!((positive.ji_cents.unwrap() - 691.201904).abs() < 1.0e-7);

        let negative = dtf0_frequency(
            55,
            &stated_tuning(700.0, 1200.0, 440.0, ToneDiamond::new(50.0, -100.0)),
            &syntonic,
        )
        .unwrap();
        assert_eq!(negative.ji_side, Some(Dtf0JiSide::Top));
        assert!((negative.ji_cents.unwrap() + 691.201904).abs() < 1.0e-7);
    }

    /// The current tuning of a fixture's numbers, with the Tone Diamond point
    /// clamped to the diamond as [`ToneDiamond::controls`] reads it.
    fn stated_tuning(generator: f64, period: f64, reference: f64, point: ToneDiamond) -> DtTuning {
        let point = point.clamped();
        DtTuning::new(period, generator, reference, point.x, point.y).expect("valid tuning")
    }

    /// The pitches 2032 ships for the syntonic temperament, extracted once
    /// from its `Top_nPer_nGen` and `Bot_nPer_nGen` tables: 1,152 top and
    /// 1,151 bottom positions, stored as 32-bit numbers.
    fn stored_2032_syntonic_table() -> Vec<(Dtf0JiSide, i16, i16, f64)> {
        let document: Value =
            serde_json::from_str(include_str!("../tests/fixtures/syntonic_2032_ji_table.json"))
                .expect("stored syntonic table");
        let mut entries = Vec::new();
        for (side, key) in [(Dtf0JiSide::Top, "top"), (Dtf0JiSide::Bottom, "bottom")] {
            for entry in document[key].as_array().expect("table side") {
                entries.push((
                    side,
                    entry["j"].as_i64().unwrap() as i16,
                    entry["k"].as_i64().unwrap() as i16,
                    entry["cents"].as_f64().unwrap(),
                ));
            }
        }
        assert_eq!(entries.len(), 1152 + 1151);
        entries
    }

    #[test]
    fn computed_syntonic_pitches_equal_the_table_2032_ships() {
        let map = syntonic().ji_map().expect("syntonic pitches");
        let mut worst = 0.0_f64;
        for (side, j, k, stored) in stored_2032_syntonic_table() {
            let computed = map
                .lookup(side, j, k)
                .unwrap_or_else(|| panic!("no computed pitch at ({j}, {k})"));
            worst = worst.max((computed - stored).abs());
        }
        // The stored numbers are 32-bit; at 19,000 cents one step of a 32-bit
        // number is 0.002 cent.
        assert!(worst < 0.002, "worst difference {worst} cent");
        assert!((map.lookup(Dtf0JiSide::Top, 0, 1).unwrap() - 691.201904).abs() < 1.0e-4);
        assert!((map.lookup(Dtf0JiSide::Bottom, 0, 1).unwrap() - 691.201904).abs() < 1.0e-4);
    }

    #[test]
    fn a_temperament_states_the_prime_map_its_pitches_are_computed_from() {
        let mut none = syntonic();
        none.prime_map_11limit.clear();
        assert!(matches!(
            none.ji_map(),
            Err(MeloSoundError::TemperamentPrimeMapShape { temperament }) if temperament == "Syntonic"
        ));
        let mut short = syntonic();
        short.prime_map_11limit = vec![vec![1, 1], vec![0, 1]];
        assert!(matches!(short.ji_map(), Err(MeloSoundError::TemperamentPrimeMapShape { .. })));
        let mut dependent = syntonic();
        dependent.prime_map_11limit = vec![vec![1, 1, 0], vec![2, 2, 0]];
        let refused = dependent.ji_map().unwrap_err();
        assert_eq!(
            refused.to_string(),
            "temperament Syntonic: a prime map's period row and generator row must be independent"
        );
        assert!(matches!(
            refused,
            MeloSoundError::TemperamentJiMap { error: Dtf0JiMapError::PrimeMapRowsDependent, .. }
        ));
        let text = include_str!("../../../../../Sounds/library/temperaments/syntonic.temperament.json")
            .replace("\"prime_map_11limit\"", "\"prime_map_removed\"");
        assert!(matches!(read_temperament_str(&text), Err(MeloSoundError::TemperamentUnreadable(_))));
    }

    #[test]
    fn the_sound_library_text_reads_into_its_three_lists() {
        let library = read_sound_library_text(
            r#"{"temperaments":["t"],"bodies":["b1","b2"],"sounds":[{"file_name":"a.melosound","text":"s"}]}"#,
        )
        .unwrap();
        assert_eq!(library.temperaments, vec!["t".to_string()]);
        assert_eq!(library.bodies, vec!["b1".to_string(), "b2".to_string()]);
        assert_eq!(library.sounds, vec![("a.melosound".to_string(), "s".to_string())]);
        assert!(matches!(
            read_sound_library_text("not json"),
            Err(MeloSoundError::LibraryTextUnreadable(_))
        ));
        for (text, name) in [
            (r#"{"bodies":[],"sounds":[]}"#, "temperaments"),
            (r#"{"temperaments":[1],"bodies":[],"sounds":[]}"#, "temperaments"),
            (r#"{"temperaments":[],"bodies":"b","sounds":[]}"#, "bodies"),
            (r#"{"temperaments":[],"bodies":[]}"#, "sounds"),
            (r#"{"temperaments":[],"bodies":[],"sounds":[{"text":"{}"}]}"#, "file_name"),
            (r#"{"temperaments":[],"bodies":[],"sounds":[{"file_name":"a","text":2}]}"#, "text"),
        ] {
            match read_sound_library_text(text) {
                Err(MeloSoundError::LibraryTextMemberInvalid { name: found }) => assert_eq!(found, name, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_temperament_states_its_five_limit_comma() {
        let file = include_str!("../../../../../Sounds/library/temperaments/syntonic.temperament.json");
        assert_eq!(read_temperament_str(file).unwrap().comma_5limit, [-4, 4, -1]);
        let mut resource: Value = serde_json::from_str(file).unwrap();
        resource.as_object_mut().unwrap().remove("comma_5limit");
        let refused = read_temperament_str(&resource.to_string()).unwrap_err();
        assert!(matches!(refused, MeloSoundError::TemperamentCommaMissing));
        assert_eq!(refused.to_string(), "Temperament has no exact comma");
        resource["comma_5limit"] = serde_json::json!([-4, 4, -1, 0]);
        let refused = read_temperament_str(&resource.to_string()).unwrap_err();
        assert!(matches!(refused, MeloSoundError::TemperamentCommaShape { length: 4 }));
        assert_eq!(refused.to_string(), "Invalid five-limit comma");
    }

    #[test]
    fn the_component_finds_the_first_temperament_with_a_snapshot_definition() {
        let engine = real_engine();
        let syntonic_comma = [[-4, 4, -1, 0, 0]];
        assert_eq!(
            engine
                .temperament_with_exact_definition("[[1,1,0,-3,11];[0,1,4,10,-13]]", &syntonic_comma)
                .unwrap(),
            "Syntonic"
        );
        // Dbl_Meantone tempers out the same comma with another mapping.
        assert_eq!(
            engine
                .temperament_with_exact_definition("[[2,2,0,-6,22];[0,2,8,20,-26]]", &syntonic_comma)
                .unwrap(),
            "Dbl_Meantone"
        );
        for (mapping, commas) in [
            ("[[1,1,0,-3,11];[0,1,4,10,-13]]", vec![[-4, 4, -1, 1, 0]]),
            ("[[1,1,0,-3,11];[0,1,4,10,-14]]", vec![[-4, 4, -1, 0, 0]]),
            ("[[1,1,0,-3,11];[0,1,4,10,-13]]", Vec::new()),
        ] {
            let refused = engine.temperament_with_exact_definition(mapping, &commas).unwrap_err();
            assert!(matches!(refused, MeloSoundError::NoTemperamentWithExactDefinition));
            assert_eq!(
                refused.to_string(),
                "no temperament of the sound library has the snapshot's exact definition"
            );
        }
    }

    #[test]
    fn string_modes_use_tone_diamond_lambda_not_raw_x_percent() {
        let mut temp = syntonic();
        temp.partials.n_period = vec![Some(0), Some(0), Some(0)];
        temp.partials.n_generator = vec![Some(0), Some(0), Some(0)];

        let mut s = a_sound();
        s.tuning.tone_diamond = ToneDiamond::new(51.798561, -43.0);

        let f0 = 100.0;
        let modes = string_modes(&s, &temp, f0, 3, 48_000.0);
        let harmonic_cents = 1200.0 * 3.0_f32.log2();
        let lambda = s.tuning.tone_diamond().controls().lambda;
        let expected = f0 * 2f32.powf(((1.0 - lambda) * harmonic_cents) / 1200.0);
        let wrong_x_percent =
            f0 * 2f32.powf(((1.0 - s.tuning.tone_diamond.x / 100.0) * harmonic_cents) / 1200.0);

        assert!((modes[2].freq_hz - expected).abs() < 0.01);
        assert!(
            (modes[2].freq_hz - wrong_x_percent).abs() > 20.0,
            "mode placement must not use raw X/100"
        );
    }

    #[test]
    fn partial_one_is_fundamental() {
        let modes = string_modes(&a_sound(), &syntonic(), 220.0, 4, 48_000.0);
        assert!((modes[0].freq_hz - 220.0).abs() < 0.01);
        assert!((modes[1].freq_hz - 440.0).abs() < 0.5);
    }

    #[test]
    fn five_limit_drops_the_seventh_partial() {
        let mut s = a_sound();
        s.tuning.prime_limit = 0; // 5-limit
        let modes = string_modes(&s, &syntonic(), 220.0, 7, 48_000.0);
        // partial 7 (prime 7 > 5) must be absent: no mode near 7*220 in the harmonic case.
        // here Tone Diamond lambda=0 so freqs are harmonic; check none is ~1540 Hz.
        assert!(modes.iter().all(|m| (m.freq_hz - 1540.0).abs() > 5.0));
    }

    #[test]
    fn body_modes_carry_rate() {
        let b = Body {
            name: "B".into(),
            modes: vec![[200.0, 1.0, 60.0], [0.0, 1.0, 1.0]],
        };
        let m = body_modes(&b);
        assert_eq!(m.len(), 1);
        assert!(m[0].rate_hz > 0.0 && m[0].freq_hz == 200.0);
    }

    #[test]
    fn voice_plays_and_releases() {
        let sr = 48_000.0;
        let snd = a_sound();
        let temp = syntonic();
        let strm = string_modes(&snd, &temp, 220.0, MAX_STR, sr);
        let mut v = ModalVoice::new();
        v.start(&strm, &snd.voice_params(), sr, 0.9);
        let tab: Vec<f32> = (0..4096)
            .map(|i| (std::f32::consts::TAU * i as f32 / 4096.0).sin())
            .collect();
        let mut e = 0.0f32;
        for _ in 0..(0.2 * sr) as usize {
            let s = v.tick(0.0, &tab);
            e += s * s;
        }
        assert!(e > 0.0, "voice should be audible");
        v.release();
        for _ in 0..(2.0 * sr) as usize {
            v.tick(0.0, &tab);
        }
        assert!(!v.is_active(), "voice must stop after release");
    }

    fn load_real_syntonic() -> Temperament {
        // The real 64-partial 2032 syntonic table (not the 7-entry fixture above).
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/temperaments/syntonic.temperament.json"
        );
        read_temperament_str(&std::fs::read_to_string(path).expect("read syntonic file"))
            .expect("real syntonic temperament file")
    }

    #[test]
    fn partial_table_reaches_64() {
        let t = load_real_syntonic();
        let mut s = a_sound();
        s.tuning.prime_limit = 2; // 11-limit: the mask drops nothing in the table
                                  // Low f0 keeps even partial 64 well under Nyquist.
        let modes = string_modes(&s, &t, 55.0, MAX_STR, 48_000.0);
        // All 41 non-`na` table partials survive at 11-limit / 55 Hz.
        assert_eq!(
            modes.len(),
            41,
            "should voice all 41 table partials, got {}",
            modes.len()
        );
        // Partial 64 (nPer=6, nGen=0 → 6 octaves) lands at 55·64 = 3520 Hz.
        assert!(
            modes.iter().any(|m| (m.freq_hz - 3520.0).abs() < 1.0),
            "partial 64 (~3520 Hz) must be present"
        );
    }

    #[test]
    fn five_limit_keeps_27_of_41() {
        let t = load_real_syntonic();
        let mut s = a_sound();
        s.tuning.prime_limit = 0; // 5-limit drops every multiple of 7 and 11 (14 of 41)
        let modes = string_modes(&s, &t, 55.0, MAX_STR, 48_000.0);
        assert_eq!(modes.len(), 27);
    }

    #[test]
    fn syntonic_five_limit_presets_stay_five_limit_under_positive_richness() {
        let engine = real_engine();
        let temp = load_real_syntonic();
        for sound in engine.sounds.values() {
            if sound.tuning.temperament == "syntonic" && sound.tuning.prime_limit == 0 {
                let modes = string_modes_with_arousal(
                    sound,
                    &temp,
                    55.0,
                    MAX_MODES,
                    48_000.0,
                    None,
                    ArousalComponentControls {
                        richness: 1.0,
                        ..ArousalComponentControls::neutral()
                    },
                );
                assert_eq!(
                    modes.len(),
                    27,
                    "{} should stay within the 5-limit host count",
                    sound.meta.name
                );
            }
        }
    }

    #[test]
    fn nyquist_drops_partials_at_or_above_half_sr() {
        let t = load_real_syntonic();
        let s = a_sound(); // 11-limit, Tone Diamond x=0 → harmonic placement
                           // sr = 4000 → Nyquist 2000. At f0 = 220, partial 9 = 1980 Hz (kept), 10 = 2200 (dropped).
        let modes = string_modes(&s, &t, 220.0, MAX_STR, 4_000.0);
        assert!(
            modes.iter().all(|m| m.freq_hz < 2000.0),
            "DTNyqMultiply must drop >= sr/2"
        );
        assert!(
            modes.iter().any(|m| m.freq_hz > 1500.0),
            "low partials kept"
        );
    }

    #[test]
    fn string_gain_is_stringgains_over_rate() {
        let t = load_real_syntonic();
        let s = a_sound(); // partial 1 StringGains = 1.0; rate = ln(1000)/10 ≈ 0.69078
        let modes = string_modes(&s, &t, 220.0, MAX_STR, 48_000.0);
        // 2032 (traced in 2032.mxf): resonators~ gain field = StringGains / rate. So gain·rate
        // recovers StringGains (1.0 for partial 1), and the gain itself is inflated (÷ rate < 1).
        let g_rate = modes[0].gain * modes[0].rate_hz;
        assert!(
            (g_rate - 1.0).abs() < 1e-3,
            "gain·rate must equal StringGains(1)=1.0, got {g_rate}"
        );
        assert!(
            modes[0].gain > 1.2,
            "gain field is StringGains/rate, not raw"
        );
    }

    #[test]
    fn pluck_position_stored_value_preserved_not_overridden() {
        let t = syntonic();
        let mut s99 = a_sound();
        s99.exciter.pluck.position = 99.0;
        let modes_99 = string_modes(&s99, &t, 220.0, 4, 48_000.0);

        let mut s50 = a_sound();
        s50.exciter.pluck.position = 50.0;
        let modes_50 = string_modes(&s50, &t, 220.0, 4, 48_000.0);

        let differ = modes_99
            .iter()
            .zip(modes_50.iter())
            .any(|(a, b)| (a.gain - b.gain).abs() > 1.0e-3);
        assert!(
            differ,
            "pos=0.99 and pos=0.50 must produce distinguishable gain vectors"
        );
    }

    #[test]
    fn pluck_position_out_of_range_clamps() {
        let t = syntonic();
        let mut s_low = a_sound();
        s_low.exciter.pluck.position = 30.0;
        let modes_low = string_modes(&s_low, &t, 220.0, 4, 48_000.0);
        let s_default = a_sound();
        let modes_default = string_modes(&s_default, &t, 220.0, 4, 48_000.0);
        for (a, b) in modes_low.iter().zip(modes_default.iter()) {
            assert!(
                (a.gain - b.gain).abs() < 1.0e-6,
                "pluck=30 clamped-to-50 must equal default-50 gain"
            );
        }

        let mut s_high = a_sound();
        s_high.exciter.pluck.position = 100.0;
        let modes_high = string_modes(&s_high, &t, 220.0, 4, 48_000.0);
        let mut s99 = a_sound();
        s99.exciter.pluck.position = 99.0;
        let modes_99 = string_modes(&s99, &t, 220.0, 4, 48_000.0);
        for (a, b) in modes_high.iter().zip(modes_99.iter()) {
            assert!(
                (a.gain - b.gain).abs() < 1.0e-6,
                "pluck=100 clamped-to-99 must equal explicit-99 gain"
            );
        }
    }

    #[test]
    fn pluck_position_setter_refuses_finite_out_of_range() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");

        let before = engine.pluck_position().unwrap();
        assert!(matches!(
            engine.set_pluck_position(49.0),
            Err(MeloSoundError::LiveParameterOutOfRange { path: "exciter.pluck_position", value, min, max })
                if value == 49.0 && min == 50.0 && max == 99.0
        ));
        assert_eq!(engine.pluck_position().unwrap(), before, "49 is refused and changes nothing");
        assert!(matches!(
            engine.set_pluck_position(100.0),
            Err(MeloSoundError::LiveParameterOutOfRange { value, .. }) if value == 100.0
        ));
        assert_eq!(engine.pluck_position().unwrap(), before, "100 is refused and changes nothing");
        engine.set_pluck_position(50.0).expect("50 is in range");
        assert_eq!(engine.pluck_position().unwrap(), 50.0);
        engine.set_pluck_position(99.0).expect("99 is in range");
        assert_eq!(engine.pluck_position().unwrap(), 99.0);
        assert!(
            engine.set_pluck_position(f32::NAN).is_err(),
            "NaN must error"
        );
        assert!(
            engine.set_pluck_position(f32::INFINITY).is_err(),
            "Inf must error"
        );
    }

    #[test]
    fn pluck_position_comb_formula_at_half_string() {
        let t = syntonic();
        let mut s = a_sound();
        s.exciter.pluck.position = 50.0;
        let modes = string_modes(&s, &t, 220.0, 4, 48_000.0);
        let g1 = modes[0].gain * modes[0].rate_hz;
        let g2 = modes[1].gain * modes[1].rate_hz;
        let g3 = modes[2].gain * modes[2].rate_hz;
        assert!(
            (g1 - 1.0).abs() < 1.0e-4,
            "half-string h=1 must be 1.0, got {g1}"
        );
        assert!(g2 < 1.0e-4, "half-string h=2 must be ~0.0, got {g2}");
        assert!(
            (g3 - 1.0).abs() < 1.0e-4,
            "half-string h=3 must be 1.0, got {g3}"
        );
    }

    fn lib_dir() -> String {
        format!(
            "{}/../../../../Sounds/library",
            env!("CARGO_MANIFEST_DIR")
        )
    }
    fn load_temp(name: &str) -> Temperament {
        let path = format!(
            "{}/temperaments/{}.temperament.json",
            lib_dir(),
            name
        );
        read_temperament_str(&std::fs::read_to_string(path).expect(name)).expect(name)
    }
    /// Reads the library directory in file-name order and builds the engine from the parsed parts.
    fn real_engine() -> ModalEngine {
        let dir = std::path::PathBuf::from(lib_dir());
        let files = |sub: &str, ext: &str| -> Vec<std::path::PathBuf> {
            let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
                .expect("read library subdirectory")
                .map(|entry| entry.expect("dir entry").path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
                .collect();
            paths.sort();
            paths
        };
        let text = |p: &std::path::PathBuf| std::fs::read_to_string(p).expect("read library file");
        let temperaments = files("temperaments", "json")
            .iter()
            .map(|p| read_temperament_str(&text(p)).expect("temperament"))
            .collect();
        let bodies = files("bodies", "json")
            .iter()
            .map(|p| read_body_str(&text(p)).expect("body"))
            .collect();
        let sounds = files("sounds", "melosound")
            .iter()
            .map(|p| read_melo_sound_str(&text(p)).expect("sound"))
            .collect();
        ModalEngine::from_parts(temperaments, bodies, sounds).expect("library")
    }

    /// The motion controls and the retained-energy start value give the
    /// numbers the engine compiled in before each sound stated its own, also
    /// across a sound switch with the controls engaged; a sound with other
    /// numbers is played with its own.
    #[test]
    fn expression_numbers_come_from_the_current_sound_across_a_switch() {
        let mut engine = real_engine();
        assert_eq!(
            engine.arousal_component("expression_axis.arousal.retained_energy").unwrap().to_bits(),
            (-0.65f32).to_bits()
        );
        engine.set_motion_vibrato_intensity(0.6).unwrap();
        engine.set_tremolo_intensity(0.4).unwrap();
        let switch_to = engine.instruments()[3].clone();
        engine.set_instrument(&switch_to).unwrap();
        assert_eq!(engine.motion_vibrato_amount.to_bits(), (0.03f32 * 0.6).to_bits());
        assert_eq!(engine.motion_vibrato_speed_hz.to_bits(), (4.5f32 + (7.0 - 4.5) * 0.6).to_bits());
        assert_eq!(engine.tremolo_depth.to_bits(), (0.75f32 * 0.4).to_bits());
        assert_eq!(engine.tremolo_speed_hz.to_bits(), (4.5f32 + (7.0 - 4.5) * 0.4).to_bits());
        assert_eq!(engine.motion_vibrato_intensity().to_bits(), ((0.03f32 * 0.6) / 0.03).to_bits());
        assert_eq!(engine.tremolo_intensity().to_bits(), ((0.75f32 * 0.4) / 0.75).to_bits());
        assert_eq!(
            engine.arousal_component("expression_axis.arousal.retained_energy").unwrap().to_bits(),
            (-0.65f32).to_bits()
        );

        // A sound with other numbers is played with its own.
        let mut other = engine.current_sound().unwrap().clone();
        other.meta.name = "other numbers".into();
        other.expression.tremolo_intensity.depth_max = 0.5;
        other.expression.arousal.retained_energy = 0.25;
        engine
            .set_live_melo_sound_json(&melo_sound_to_string(&other).unwrap())
            .unwrap();
        assert_eq!(engine.tremolo_depth.to_bits(), (0.5f32 * 0.4).to_bits());
        assert_eq!(
            engine.arousal_component("expression_axis.arousal.retained_energy").unwrap(),
            -0.25
        );

        // A retained-energy value the player set stays through a switch.
        engine
            .set_arousal_component("expression_axis.arousal.retained_energy", -0.4)
            .unwrap();
        engine.set_instrument(&switch_to).unwrap();
        assert_eq!(
            engine.arousal_component("expression_axis.arousal.retained_energy").unwrap(),
            -0.4
        );
    }

    #[test]
    fn the_next_note_on_takes_the_oldest_held_note_only_when_no_voice_is_free_or_releasing() {
        let mut engine = real_engine();
        let capacity = engine.voice_capacity() as u16;
        let first = 40u16;
        for note in first..first + capacity {
            // While a voice is free, nothing gives way.
            assert_eq!(engine.held_note_2032_taken_by_next_note_on(), None);
            engine.note_on_2032(note, 0.9).unwrap();
        }
        // Every voice is held: the oldest gives way.
        assert_eq!(engine.held_note_2032_taken_by_next_note_on(), Some(first));

        // A voice that is already releasing gives way before any held note.
        engine.note_off_2032(first + 3).unwrap();
        assert_eq!(engine.held_note_2032_taken_by_next_note_on(), None);
        engine.note_on_2032(first + capacity, 0.9).unwrap();
        assert_eq!(engine.active_voice_count(), capacity as usize);
        assert_eq!(engine.held_note_2032_taken_by_next_note_on(), Some(first));
    }

    #[test]
    fn transposing_the_reference_by_a_lattice_interval_scales_the_reference_tone() {
        let mut engine = real_engine();
        let before = engine.tuning_reference_tone().unwrap();
        let period = engine.tuning_period_cents().unwrap();
        let generator = engine.tuning_generator_cents().unwrap();

        // One period up.
        let up = engine.transpose_reference_by_lattice_interval(1, 0).unwrap();
        assert!((up - before * 2.0f32.powf(period / 1200.0)).abs() < 1.0e-3);
        assert_eq!(engine.tuning_reference_tone().unwrap(), up);

        // Back down, then up a major second: two generators less one period.
        engine.transpose_reference_by_lattice_interval(-1, 0).unwrap();
        let second = engine.transpose_reference_by_lattice_interval(-1, 2).unwrap();
        let cents = 2.0 * generator - period;
        assert!((second - before * 2.0f32.powf(cents / 1200.0)).abs() < 1.0e-2);
    }
    fn stereo_rms(left: &[f32], right: &[f32]) -> f32 {
        let n = left.len().min(right.len());
        if n == 0 {
            return 0.0;
        }
        let energy = left
            .iter()
            .zip(right.iter())
            .take(n)
            .map(|(l, r)| l * l + r * r)
            .sum::<f32>();
        (energy / ((n * 2) as f32)).sqrt()
    }

    fn stereo_diff_rms(a_left: &[f32], a_right: &[f32], b_left: &[f32], b_right: &[f32]) -> f32 {
        let n = a_left
            .len()
            .min(a_right.len())
            .min(b_left.len())
            .min(b_right.len());
        if n == 0 {
            return 0.0;
        }
        let energy = a_left
            .iter()
            .zip(a_right.iter())
            .zip(b_left.iter().zip(b_right.iter()))
            .take(n)
            .map(|((al, ar), (bl, br))| {
                let dl = al - bl;
                let dr = ar - br;
                dl * dl + dr * dr
            })
            .sum::<f32>();
        (energy / ((n * 2) as f32)).sqrt()
    }

    fn highpass(samples: &[f32], cutoff_hz: f32) -> Vec<f32> {
        let sr = 48_000.0;
        let rc = 1.0 / (std::f32::consts::TAU * cutoff_hz);
        let dt = 1.0 / sr;
        let alpha = rc / (rc + dt);
        let mut out = Vec::with_capacity(samples.len());
        let mut prev_y = 0.0f32;
        let mut prev_x = 0.0f32;
        for &x in samples {
            let y = alpha * (prev_y + x - prev_x);
            out.push(y);
            prev_y = y;
            prev_x = x;
        }
        out
    }

    fn mono_rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        let energy = samples.iter().map(|sample| sample * sample).sum::<f32>();
        (energy / samples.len() as f32).sqrt()
    }

    fn render_mono(engine: &mut ModalEngine, frames: usize) -> Vec<f32> {
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        engine.render(&mut left, &mut right);
        left.iter()
            .zip(right.iter())
            .map(|(l, r)| (l + r) * 0.5)
            .collect()
    }

    fn render_note(engine: &mut ModalEngine, note: u16) -> (Vec<f32>, Vec<f32>) {
        engine.note_on_2032(note, 0.9).expect("DTf0 note on");
        let mut left = vec![0.0; 4096];
        let mut right = vec![0.0; 4096];
        engine.render(&mut left, &mut right);
        (left, right)
    }

    #[test]
    fn arousal_zero_changes_nothing() {
        let mut dry = real_engine();
        let mut zero = real_engine();
        dry.set_instrument("Harpsichord").expect("known instrument");
        zero.set_instrument("Harpsichord")
            .expect("known instrument");
        zero.set_arousal(0.0).expect("arousal zero");

        let dry_render = render_note(&mut dry, 50);
        let zero_render = render_note(&mut zero, 50);
        assert_eq!(dry_render.0, zero_render.0);
        assert_eq!(dry_render.1, zero_render.1);
    }

    #[test]
    fn arousal_positive_changes_timbre_without_master_gain_boost() {
        let mut chaos = real_engine();
        chaos
            .set_instrument("Harpsichord")
            .expect("known instrument");
        chaos.set_arousal(1.0).expect("arousal chaos");
        let base = chaos.arousal_base.expect("base");
        assert!((base.brightness - 0.0).abs() < 1.0e-6);
        assert!((chaos.master_gain - base.master).abs() < 1.0e-6);

        let chaos_render = render_note(&mut chaos, 50);
        let max_abs = chaos_render
            .0
            .iter()
            .chain(chaos_render.1.iter())
            .fold(0.0f32, |acc, sample| acc.max(sample.abs()));
        assert!(
            max_abs <= 1.0,
            "arousal +1 must not clip, max_abs={max_abs}"
        );
    }

    #[test]
    fn arousal_zero_stays_dry_after_dynamics_macro() {
        let mut dynamics_only = real_engine();
        let mut moved = real_engine();
        dynamics_only
            .set_instrument("Harpsichord")
            .expect("known instrument");
        moved
            .set_instrument("Harpsichord")
            .expect("known instrument");
        dynamics_only
            .set_dynamics_macro(1.0)
            .expect("dynamics macro");
        moved.set_dynamics_macro(1.0).expect("dynamics macro");
        moved.set_arousal(0.8).expect("arousal move");
        moved.set_arousal(0.0).expect("arousal zero");

        let dry_render = render_note(&mut dynamics_only, 50);
        let moved_render = render_note(&mut moved, 50);
        assert_eq!(dry_render.0, moved_render.0);
        assert_eq!(dry_render.1, moved_render.1);
    }

    #[test]
    fn the_stated_envelope_reaches_the_voice_unchanged() {
        let mut snd = a_sound();
        snd.exciter.bow = Adsr4 { attack: 47.0, decay: 3.0, sustain: 120.0, release: 9.0 };
        assert_eq!(snd.voice_params().bow_adsr, [47.0, 3.0, 120.0, 9.0]);
    }

    #[test]
    fn expression_axes_restore_pristine_values_after_neutral_return() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_brightness(80.0).expect("brightness");
        engine.set_arousal(0.5).expect("arousal on");
        engine.set_dynamics_macro(0.3).expect("dynamics on");
        engine.set_arousal(0.0).expect("arousal off");
        assert_eq!(engine.brightness().expect("read"), 80.0);

        let mut mirror = real_engine();
        mirror
            .set_instrument("Harpsichord")
            .expect("known instrument");
        mirror.set_brightness(80.0).expect("brightness");
        mirror.set_dynamics_macro(0.3).expect("dynamics on");
        mirror.set_arousal(0.5).expect("arousal on");
        mirror.set_arousal(0.0).expect("arousal off");
        mirror.set_dynamics_macro(0.0).expect("dynamics off");
        assert_eq!(mirror.brightness().expect("read"), 80.0);
    }

    #[test]
    fn base_arousal_negative_half_is_gentler_than_component_axes() {
        let scale = library_expression().arousal.negative_scale;
        assert_eq!(base_arousal_effective_axis(1.0, scale), 1.0);
        assert_eq!(base_arousal_effective_axis(0.0, scale), 0.0);
        assert_eq!(base_arousal_effective_axis(-1.0, scale), -0.25);
        assert_eq!(base_arousal_effective_axis(-0.5, scale), -0.125);
    }

    #[test]
    fn richness_component_live_edit_materially_changes_held_voice() {
        let mut base = real_engine();
        let mut rich = real_engine();
        for engine in [&mut base, &mut rich] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.set_reverb_mix(0.0).expect("dry reverb");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }

        let before = rich.active_voice_count();
        rich.set_arousal_component("expression_axis.arousal.richness", 1.0)
            .expect("live Richness");
        assert_eq!(rich.active_voice_count(), before);

        let mut base_l = vec![0.0f32; 24_000];
        let mut base_r = vec![0.0f32; 24_000];
        let mut rich_l = vec![0.0f32; 24_000];
        let mut rich_r = vec![0.0f32; 24_000];
        base.render(&mut base_l, &mut base_r);
        rich.render(&mut rich_l, &mut rich_r);

        let diff = base_l
            .iter()
            .zip(rich_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = base_l.iter().map(|sample| sample.abs()).sum::<f32>();
        assert!(
            diff > signal * 0.10,
            "held Richness edit should materially change the render, diff {diff}, signal {signal}"
        );
    }

    #[test]
    fn richness_decrease_quenches_held_upper_partial_state() {
        let mut sweep = real_engine();
        sweep
            .set_instrument("Harpsichord")
            .expect("known instrument");
        sweep.set_reverb_mix(0.0).expect("dry reverb");
        sweep.set_body_model("(none)").expect("no body");
        sweep.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", 1.0)
            .expect("Richness +1");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", -1.0)
            .expect("Richness -1");

        let mut control = real_engine();
        control
            .set_instrument("Harpsichord")
            .expect("known instrument");
        control.set_reverb_mix(0.0).expect("dry reverb");
        control.set_body_model("(none)").expect("no body");
        control
            .set_arousal_component("expression_axis.arousal.richness", -1.0)
            .expect("Richness -1");
        control.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut control, 12_000);
        let _ = render_mono(&mut control, 12_000);

        let _ = render_mono(&mut sweep, 192_000);
        let _ = render_mono(&mut control, 192_000);
        let gesture = render_mono(&mut sweep, 48_000);
        let target = render_mono(&mut control, 48_000);
        let gesture_hp = highpass(&highpass(&gesture, 1_000.0), 1_000.0);
        let target_hp = highpass(&highpass(&target, 1_000.0), 1_000.0);
        let gesture_hp_rms = mono_rms(&gesture_hp);
        let target_hp_rms = mono_rms(&target_hp);

        assert!(
            gesture_hp_rms < target_hp_rms * 2.0,
            "held +1->-1 Richness upper partial tail should be quenched within a few seconds, gesture_hp={gesture_hp_rms}, target_hp={target_hp_rms}"
        );
    }

    #[test]
    fn richness_partial_decrease_quenches_held_upper_partial_state() {
        let mut sweep = real_engine();
        sweep
            .set_instrument("Harpsichord")
            .expect("known instrument");
        sweep.set_reverb_mix(0.0).expect("dry reverb");
        sweep.set_body_model("(none)").expect("no body");
        sweep.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", 1.0)
            .expect("Richness +1");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", 0.5)
            .expect("Richness +0.5");

        let mut control = real_engine();
        control
            .set_instrument("Harpsichord")
            .expect("known instrument");
        control.set_reverb_mix(0.0).expect("dry reverb");
        control.set_body_model("(none)").expect("no body");
        control
            .set_arousal_component("expression_axis.arousal.richness", 0.5)
            .expect("Richness +0.5");
        control.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut control, 12_000);
        let _ = render_mono(&mut control, 12_000);

        let gesture = render_mono(&mut sweep, 24_000);
        let target = render_mono(&mut control, 24_000);
        let gesture_hp = highpass(&highpass(&gesture, 1_000.0), 1_000.0);
        let target_hp = highpass(&highpass(&target, 1_000.0), 1_000.0);
        let gesture_hp_rms = mono_rms(&gesture_hp);
        let target_hp_rms = mono_rms(&target_hp);

        assert!(
            gesture_hp_rms < target_hp_rms * 2.0,
            "held +1->+0.5 Richness upper partial tail should be quenched, gesture_hp={gesture_hp_rms}, target_hp={target_hp_rms}"
        );
    }

    #[test]
    fn richness_positive_to_zero_keeps_neutral_voice_audible() {
        let mut sweep = real_engine();
        sweep
            .set_instrument("Harpsichord")
            .expect("known instrument");
        sweep.set_reverb_mix(0.0).expect("dry reverb");
        sweep.set_body_model("(none)").expect("no body");
        sweep.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", 1.0)
            .expect("Richness +1");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", 0.0)
            .expect("Richness 0");

        let mut control = real_engine();
        control
            .set_instrument("Harpsichord")
            .expect("known instrument");
        control.set_reverb_mix(0.0).expect("dry reverb");
        control.set_body_model("(none)").expect("no body");
        control.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut control, 12_000);
        let _ = render_mono(&mut control, 12_000);

        let gesture = render_mono(&mut sweep, 24_000);
        let target = render_mono(&mut control, 24_000);
        let gesture_rms = mono_rms(&gesture);
        let target_rms = mono_rms(&target);

        assert!(
            gesture_rms > target_rms * 0.5,
            "held +1->0 Richness should not crush neutral voice, gesture={gesture_rms}, target={target_rms}"
        );
    }

    #[test]
    fn richness_zero_to_negative_keeps_held_voice_audible() {
        let mut sweep = real_engine();
        sweep
            .set_instrument("Harpsichord")
            .expect("known instrument");
        sweep.set_reverb_mix(0.0).expect("dry reverb");
        sweep.set_body_model("(none)").expect("no body");
        sweep.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut sweep, 12_000);
        sweep
            .set_arousal_component("expression_axis.arousal.richness", -1.0)
            .expect("Richness -1");

        let mut control = real_engine();
        control
            .set_instrument("Harpsichord")
            .expect("known instrument");
        control.set_reverb_mix(0.0).expect("dry reverb");
        control.set_body_model("(none)").expect("no body");
        control
            .set_arousal_component("expression_axis.arousal.richness", -1.0)
            .expect("Richness -1");
        control.note_on_2032(50, 0.9).expect("Re0 note on");
        let _ = render_mono(&mut control, 12_000);

        let gesture = render_mono(&mut sweep, 24_000);
        let target = render_mono(&mut control, 24_000);
        let gesture_rms = mono_rms(&gesture);
        let target_rms = mono_rms(&target);

        assert!(
            gesture_rms > target_rms * 0.35,
            "held 0->-1 Richness should not silence the voice, gesture={gesture_rms}, target={target_rms}"
        );
    }

    #[test]
    fn temp_name_normalization() {
        assert_eq!(norm_temp_name("Syntonic"), "syntonic");
        assert_eq!(
            norm_temp_name("dbl_meantone"),
            norm_temp_name("dbl-meantone")
        );
        assert_eq!(norm_temp_name("dbl_meantone"), "dblmeantone");
    }

    #[test]
    fn per_preset_temperament_changes_placement() {
        let syn = load_temp("syntonic");
        let mag = load_temp("magic");
        let mut s = a_sound();
        s.tuning.temperament = "magic".into();
        s.tuning.generator_cents = 379.89;
        s.tuning.tone_diamond = ToneDiamond::new(100.0, 0.0); // m=1 → temperament map drives partial freqs
        let f0 = 220.0;
        let p3_magic = string_modes(&s, &mag, f0, MAX_STR, 48_000.0)[2].freq_hz / f0;
        let p3_syn = string_modes(&s, &syn, f0, MAX_STR, 48_000.0)[2].freq_hz / f0;
        // Magic maps partial 3 as (0,5): 5·379.89 ≈ 1899¢ ≈ 3×f0 (correct 3rd harmonic).
        assert!(
            (p3_magic - 3.0).abs() < 0.02,
            "magic places partial 3 at ~3×, got {p3_magic}"
        );
        // The syntonic map (1,1) with the magic generator misplaces it (1200+379.89 ≈ 2.49×).
        assert!(
            (p3_syn - 2.49).abs() < 0.05,
            "syntonic-map mismatch expected, got {p3_syn}"
        );
    }

    #[test]
    fn engine_loads_active_temperaments() {
        // syntonic + the 5 activated (hanson, magic, mavila, dbl-meantone, srutal)
        assert!(real_engine().temperament_count() >= 6);
    }

    #[test]
    fn engine_can_render_from_2032_note_event_through_dtf0() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let out = engine
            .note_on_2032(50, 0.9)
            .expect("2032 note-on through DTf0");
        // One period below the reference, pulled 43 percent of the way toward
        // the just-intonation pitch there, which is half a syntonic comma
        // lower. The number is exact arithmetic; the table 2032 ships holds
        // the same pitch as a 32-bit number, 0.00003 cent away.
        assert!((out.ji_cents.unwrap() + 1200.0 + 10.753_144_782).abs() < 1.0e-6);
        assert!((out.f0_hz - 73.220_179_473_7).abs() < 1.0e-9);
        assert_eq!(engine.active_voice_count(), 1);

        let mut left = vec![0.0f32; 4096];
        let mut right = vec![0.0f32; 4096];
        engine.render(&mut left, &mut right);
        let energy = left.iter().chain(right.iter()).map(|s| s * s).sum::<f32>();
        assert!(energy > 0.0, "DTf0 note event should render audible output");
        engine
            .note_off_2032(50)
            .expect("2032 note-off through DTf0");
    }

    #[test]
    fn live_edit_does_not_mutate_catalog_sound() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let catalog_brightness = engine
            .sounds
            .get("Harpsichord")
            .map(|sound| sound.resonator.brightness)
                .expect("catalog sound");

        engine.set_brightness(123.0).expect("live brightness");

        assert_eq!(
            engine
                .sounds
                .get("Harpsichord")
                .map(|sound| sound.resonator.brightness)
                .expect("catalog sound"),
            catalog_brightness
        );
        assert_eq!(engine.brightness().expect("brightness getter"), 123.0);
    }

    #[test]
    fn live_brightness_retunes_held_dtf0_voice_without_restarting_it() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");

        engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        let before = engine.active_voice_count();
        let before_f0 = engine.core.voice_f0(0).unwrap();
        engine.set_brightness(200.0).expect("live brightness");

        assert_eq!(engine.active_voice_count(), before);
        assert_eq!(engine.core.voice_f0(0).unwrap(), before_f0);
    }

    #[test]
    fn live_tuning_edit_recomputes_held_dtf0_fundamental_without_restrike() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        let note = 60;

        engine.note_on_2032(note, 0.9).expect("DTf0 note on");
        let before_f0 = engine.core.voice_f0(0).unwrap();
        engine
            .set_tuning_generator_cents(710.0)
            .expect("live generator edit");

        let held_f0 = engine.core.voice_f0(0).unwrap();
        let snd = engine.current_sound().expect("current sound");
        let expected = dtf0_frequency(
            note,
            &snd.tuning.dt_tuning().expect("stated tuning"),
            engine.dtf0_map_for(snd).expect("kernel DTf0 map"),
        )
        .expect("expected DTf0")
        .f0_hz as f32;

        assert!(
            (held_f0 - before_f0).abs() > 1.0e-4,
            "held DTF0 f0 should change after live tuning edit"
        );
        assert!(
            (held_f0 - expected).abs() < 1.0e-4,
            "held DTF0 f0 {held_f0} should match expected {expected}"
        );

        let mut fresh = real_engine();
        fresh
            .set_instrument("Harpsichord")
            .expect("known instrument");
        fresh.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        fresh
            .set_tuning_generator_cents(710.0)
            .expect("same generator edit before note-on");
        fresh.note_on_2032(note, 0.9).expect("fresh DTf0 note on");
        assert!(
            (held_f0 - fresh.core.voice_f0(0).unwrap()).abs() < 1.0e-4,
            "live-held f0 should match a fresh note at the same slider position"
        );
    }

    #[test]
    fn live_brightness_edit_changes_rendered_sound() {
        let mut base = real_engine();
        let mut edited = real_engine();
        for engine in [&mut base, &mut edited] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }

        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        base.render(&mut left, &mut right);
        edited.render(&mut left, &mut right);
        edited.set_brightness(200.0).expect("live brightness");

        let mut base_l = vec![0.0f32; 2048];
        let mut base_r = vec![0.0f32; 2048];
        let mut edited_l = vec![0.0f32; 2048];
        let mut edited_r = vec![0.0f32; 2048];
        base.render(&mut base_l, &mut base_r);
        edited.render(&mut edited_l, &mut edited_r);
        let diff = base_l
            .iter()
            .zip(edited_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();

        assert!(diff > 1.0e-5, "live edit should be audible, diff {diff}");
    }

    #[test]
    fn arousal_activity_render_is_material_for_pipes_and_harpsichord() {
        fn profile(instrument: &str) -> (f32, f32, f32, f32) {
            let mut base = real_engine();
            let mut active = real_engine();
            for engine in [&mut base, &mut active] {
                engine.set_instrument(instrument);
                engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
                engine
                    .set_arousal(1.0)
                    .expect("max Arousal opens spectral activity");
                engine.note_on_2032(50, 0.9).expect("DTf0 note on");
            }
            active
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            active
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            active
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");

            let mut scratch_l = vec![0.0f32; 512];
            let mut scratch_r = vec![0.0f32; 512];
            base.render(&mut scratch_l, &mut scratch_r);
            active.render(&mut scratch_l, &mut scratch_r);

            let mut base_l = vec![0.0f32; 48_000];
            let mut base_r = vec![0.0f32; 48_000];
            let mut active_l = vec![0.0f32; 48_000];
            let mut active_r = vec![0.0f32; 48_000];
            base.render(&mut base_l, &mut base_r);
            active.render(&mut active_l, &mut active_r);
            let base_rms = stereo_rms(&base_l, &base_r);
            let active_rms = stereo_rms(&active_l, &active_r);
            let diff_rms = stereo_diff_rms(&base_l, &base_r, &active_l, &active_r);
            let peak = active_l
                .iter()
                .chain(active_r.iter())
                .fold(0.0f32, |acc, sample| acc.max(sample.abs()));
            (base_rms, active_rms, diff_rms, peak)
        }

        for instrument in ["Pipes", "Harpsichord"] {
            let (base_rms, active_rms, diff_rms, peak) = profile(instrument);
            assert!(
                base_rms > 1.0e-6,
                "{instrument} base render should be audible"
            );
            assert!(
                active_rms > 1.0e-6,
                "{instrument} Activity render should be audible"
            );
            assert!(
                diff_rms / base_rms > 0.20,
                "{instrument} AP2 render should be plainly audible, base {base_rms}, diff {diff_rms}"
            );
            assert!(
                peak.is_finite() && peak < 2.0,
                "{instrument} Activity peak {peak}"
            );
        }
    }

    #[test]
    fn arousal_activity_is_render_identity_when_arousal_is_not_positive() {
        fn set_all_ap2(engine: &mut ModalEngine) {
            engine
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");
        }

        for instrument in ["Pipes", "Harpsichord"] {
            for arousal in [-1.0, -0.5, 0.0] {
                let mut base = real_engine();
                let mut active = real_engine();
                for engine in [&mut base, &mut active] {
                    engine.set_instrument(instrument);
                    engine.set_reverb_mix(0.0).expect("dry reverb");
                    engine.set_arousal(arousal).expect("Arousal");
                }
                set_all_ap2(&mut active);

                let base_render = render_note(&mut base, 50);
                let active_render = render_note(&mut active, 50);
                assert_eq!(
                    base_render.0, active_render.0,
                    "{instrument} left render changed at Arousal {arousal}"
                );
                assert_eq!(
                    base_render.1, active_render.1,
                    "{instrument} right render changed at Arousal {arousal}"
                );
            }
        }
    }

    #[test]
    fn arousal_activity_live_edit_is_noop_when_arousal_is_not_positive() {
        fn set_all_ap2(engine: &mut ModalEngine) {
            engine
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");
        }

        for instrument in ["Pipes", "Harpsichord"] {
            for arousal in [-1.0, -0.5, 0.0] {
                let mut base = real_engine();
                let mut active = real_engine();
                for engine in [&mut base, &mut active] {
                    engine.set_instrument(instrument);
                    engine.set_reverb_mix(0.0).expect("dry reverb");
                    engine.set_arousal(arousal).expect("Arousal");
                    engine.note_on_2032(50, 0.9).expect("DTf0 note on");
                    let mut warm_l = vec![0.0f32; 512];
                    let mut warm_r = vec![0.0f32; 512];
                    engine.render(&mut warm_l, &mut warm_r);
                }
                let voices_before = active.active_voice_count();
                set_all_ap2(&mut active);
                assert_eq!(active.active_voice_count(), voices_before);

                let mut base_l = vec![0.0f32; 4096];
                let mut base_r = vec![0.0f32; 4096];
                let mut active_l = vec![0.0f32; 4096];
                let mut active_r = vec![0.0f32; 4096];
                base.render(&mut base_l, &mut base_r);
                active.render(&mut active_l, &mut active_r);
                assert_eq!(
                    base_l, active_l,
                    "{instrument} held left render changed at Arousal {arousal}"
                );
                assert_eq!(
                    base_r, active_r,
                    "{instrument} held right render changed at Arousal {arousal}"
                );
            }
        }
    }

    #[test]
    fn arousal_activity_stored_low_activates_when_arousal_crosses_positive() {
        fn set_all_ap2(engine: &mut ModalEngine) {
            engine
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");
        }

        for instrument in ["Pipes", "Harpsichord"] {
            let mut base = real_engine();
            let mut active = real_engine();
            for engine in [&mut base, &mut active] {
                engine.set_instrument(instrument);
                engine.set_reverb_mix(0.0).expect("dry reverb");
                engine.set_arousal(-1.0).expect("low Arousal");
                engine.note_on_2032(50, 0.9).expect("DTf0 note on");
                let mut warm_l = vec![0.0f32; 512];
                let mut warm_r = vec![0.0f32; 512];
                engine.render(&mut warm_l, &mut warm_r);
            }
            set_all_ap2(&mut active);

            base.set_arousal(1.0).expect("motion Arousal high");
            active.set_arousal(1.0).expect("motion Arousal high");
            let mut base_l = vec![0.0f32; 24_000];
            let mut base_r = vec![0.0f32; 24_000];
            let mut active_l = vec![0.0f32; 24_000];
            let mut active_r = vec![0.0f32; 24_000];
            base.render(&mut base_l, &mut base_r);
            active.render(&mut active_l, &mut active_r);
            let base_rms = stereo_rms(&base_l, &base_r);
            let diff_rms = stereo_diff_rms(&base_l, &base_r, &active_l, &active_r);
            assert!(
                diff_rms / base_rms > 0.01,
                "{instrument} stored AP2 should activate when Arousal crosses positive, base {base_rms}, diff {diff_rms}"
            );
        }
    }

    #[test]
    fn low_arousal_keeps_continuous_pipes_and_harpsichord_audible() {
        fn profile(instrument: &str, ap2: bool) -> f32 {
            let mut engine = real_engine();
            engine.set_instrument(instrument);
            engine.set_reverb_mix(0.0).expect("dry reverb");
            engine.set_arousal(-1.0).expect("low Arousal");
            if ap2 {
                engine
                    .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                    .expect("Host Shimmer Activity");
                engine
                    .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                    .expect("Dop Shimmer Activity");
                engine
                    .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                    .expect("Dop Jitter Activity");
            }
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
            let mut warm_l = vec![0.0f32; 512];
            let mut warm_r = vec![0.0f32; 512];
            engine.render(&mut warm_l, &mut warm_r);
            let mut left = vec![0.0f32; 24_000];
            let mut right = vec![0.0f32; 24_000];
            engine.render(&mut left, &mut right);
            stereo_rms(&left, &right)
        }

        for instrument in ["Pipes", "Harpsichord"] {
            let dry = profile(instrument, false);
            let ap2 = profile(instrument, true);
            assert!(
                dry > 1.0e-5,
                "{instrument} low Arousal should remain audible without AP2, rms {dry}"
            );
            assert!(
                ap2 > 1.0e-5,
                "{instrument} low Arousal should remain audible with AP2 maxed, rms {ap2}"
            );
        }
    }

    #[test]
    fn live_low_arousal_transition_keeps_continuous_pipes_and_harpsichord_audible() {
        fn profile(instrument: &str, doppelganger: bool) -> (f32, f32, usize) {
            let mut engine = real_engine();
            engine.set_instrument(instrument);
            engine.set_reverb_mix(0.0).expect("dry reverb");
            engine.set_arousal(1.0).expect("max Arousal");
            if doppelganger {
                engine
                    .set_arousal_component("expression_axis.arousal.doppelganger", 1.0)
                    .expect("Doppelganger");
            }
            engine
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
            let mut high_l = vec![0.0f32; 12_000];
            let mut high_r = vec![0.0f32; 12_000];
            engine.render(&mut high_l, &mut high_r);
            engine.set_arousal(-1.0).expect("low Arousal");
            let mut low_l = vec![0.0f32; 24_000];
            let mut low_r = vec![0.0f32; 24_000];
            engine.render(&mut low_l, &mut low_r);
            (
                stereo_rms(&high_l, &high_r),
                stereo_rms(&low_l, &low_r),
                engine.active_voice_count(),
            )
        }

        for (instrument, doppelganger) in [
            ("Pipes", false),
            ("Pipes", true),
            ("Harpsichord", false),
            ("Harpsichord", true),
        ] {
            let (high, low, voices) = profile(instrument, doppelganger);
            assert!(voices > 0, "{instrument} should retain the held voice");
            assert!(high > 1.0e-5, "{instrument} high Arousal rms {high}");
            assert!(
                low / high > 0.20,
                "{instrument} low Arousal transition should remain audible, high {high}, low {low}"
            );
        }
    }

    #[test]
    fn low_arousal_continuous_pipes_and_harpsichord_keep_keyboard_range_audible() {
        fn profile(instrument: &str, note: u16) -> f32 {
            let mut engine = real_engine();
            engine.set_instrument(instrument);
            engine.set_reverb_mix(0.0).expect("dry reverb");
            engine.set_arousal(-1.0).expect("low Arousal");
            engine
                .set_arousal_component("expression_axis.arousal.host_shimmer_activity", 1.0)
                .expect("Host Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_shimmer_activity", 1.0)
                .expect("Dop Shimmer Activity");
            engine
                .set_arousal_component("expression_axis.arousal.dop_jitter_activity", 1.0)
                .expect("Dop Jitter Activity");
            engine.note_on_2032(note, 0.9).expect("DTf0 note on");
            let mut left = vec![0.0f32; 24_000];
            let mut right = vec![0.0f32; 24_000];
            engine.render(&mut left, &mut right);
            stereo_rms(&left, &right)
        }

        for instrument in ["Pipes", "Harpsichord"] {
            for note in [38_u16, 44, 50, 56, 62, 68] {
                let rms = profile(instrument, note);
                assert!(
                    rms > 1.0e-4,
                    "{instrument} note {note} should remain audible at low Arousal, rms {rms}"
                );
            }
        }
    }

    #[test]
    fn live_reverb_mix_edit_changes_rendered_sound() {
        let mut dry = real_engine();
        let mut wet = real_engine();
        for engine in [&mut dry, &mut wet] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine
                .set_reverb_room_size(0.95)
                .expect("large room for test");
            engine.set_reverb_damping(0.2).expect("moderate damping");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }
        dry.set_reverb_mix(0.0).expect("dry reverb mix");
        wet.set_reverb_mix(1.0).expect("wet reverb mix");

        let mut dry_l = vec![0.0f32; 48_000];
        let mut dry_r = vec![0.0f32; 48_000];
        let mut wet_l = vec![0.0f32; 48_000];
        let mut wet_r = vec![0.0f32; 48_000];
        dry.render(&mut dry_l, &mut dry_r);
        wet.render(&mut wet_l, &mut wet_r);

        let diff = dry_l
            .iter()
            .zip(wet_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = dry_l.iter().map(|sample| sample.abs()).sum::<f32>();

        assert!(
            signal > 0.0 && diff / signal > 0.10,
            "reverb mix dry/wet render should materially differ, diff {diff}, signal {signal}"
        );
    }

    #[test]
    fn full_wet_reverb_return_is_audible_against_dry_signal() {
        let mut dry = real_engine();
        let mut wet = real_engine();
        for engine in [&mut dry, &mut wet] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }
        dry.set_reverb_mix(0.0).expect("dry reverb mix");
        wet.set_reverb_mix(1.0).expect("wet reverb mix");

        let mut dry_l = vec![0.0f32; 48_000];
        let mut dry_r = vec![0.0f32; 48_000];
        let mut wet_l = vec![0.0f32; 48_000];
        let mut wet_r = vec![0.0f32; 48_000];
        dry.render(&mut dry_l, &mut dry_r);
        wet.render(&mut wet_l, &mut wet_r);

        let dry_rms = stereo_rms(&dry_l, &dry_r);
        let wet_rms = stereo_rms(&wet_l, &wet_r);
        let ratio = wet_rms / dry_rms.max(f32::EPSILON);

        assert!(
            ratio > 0.45,
            "full-wet reverb return should be audible against dry signal, dry_rms {dry_rms}, wet_rms {wet_rms}, ratio {ratio}"
        );
    }

    #[test]
    fn live_reverb_mix_edit_changes_held_voice_render() {
        let mut base = real_engine();
        let mut edited = real_engine();
        for engine in [&mut base, &mut edited] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine
                .set_reverb_room_size(0.95)
                .expect("large room for test");
            engine.set_reverb_damping(0.2).expect("moderate damping");
            engine.set_reverb_mix(0.0).expect("start dry");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }

        let mut scratch_l = vec![0.0f32; 4096];
        let mut scratch_r = vec![0.0f32; 4096];
        base.render(&mut scratch_l, &mut scratch_r);
        edited.render(&mut scratch_l, &mut scratch_r);
        edited.set_reverb_mix(1.0).expect("live wet edit");

        let mut base_l = vec![0.0f32; 48_000];
        let mut base_r = vec![0.0f32; 48_000];
        let mut edited_l = vec![0.0f32; 48_000];
        let mut edited_r = vec![0.0f32; 48_000];
        base.render(&mut base_l, &mut base_r);
        edited.render(&mut edited_l, &mut edited_r);

        let diff = base_l
            .iter()
            .zip(edited_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = base_l.iter().map(|sample| sample.abs()).sum::<f32>();

        assert!(
            signal > 0.0 && diff / signal > 0.10,
            "held-voice reverb mix edit should materially change the render, diff {diff}, signal {signal}"
        );
    }

    #[test]
    fn live_tone_diamond_x_edit_changes_held_major_seventh_render() {
        let mut base = real_engine();
        let mut edited = real_engine();
        for engine in [&mut base, &mut edited] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine
                .set_tone_diamond_y(0.0)
                .expect("Tone Diamond midpoint Y");
            engine
                .set_tone_diamond_x(0.0)
                .expect("harmonic Tone Diamond X");
            // Syntonic DTf0 lattice notes rooted at (0,0): root, fifth, major third,
            // and major seventh. This mirrors the user-reported held major-7th case.
            for note in [62, 69, 90, 97] {
                engine.note_on_2032(note, 0.8).expect("DTf0 chord note on");
            }
        }

        let mut scratch_l = vec![0.0f32; 2048];
        let mut scratch_r = vec![0.0f32; 2048];
        base.render(&mut scratch_l, &mut scratch_r);
        edited.render(&mut scratch_l, &mut scratch_r);
        edited
            .set_tone_diamond_x(100.0)
            .expect("tempered Tone Diamond X");

        let mut base_l = vec![0.0f32; 4096];
        let mut base_r = vec![0.0f32; 4096];
        let mut edited_l = vec![0.0f32; 4096];
        let mut edited_r = vec![0.0f32; 4096];
        base.render(&mut base_l, &mut base_r);
        edited.render(&mut edited_l, &mut edited_r);

        let diff = base_l
            .iter()
            .zip(edited_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = base_l.iter().map(|sample| sample.abs()).sum::<f32>();

        assert!(
            signal > 0.0 && diff / signal > 0.01,
            "held major-7th render should change after Tone Diamond X edit, diff {diff}, signal {signal}"
        );
    }

    #[test]
    fn body_xfade_live_edit_keeps_voices_allocated() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        let before = engine.active_voice_count();

        engine.set_body_xfade(90.0).expect("live body xfade");

        assert_eq!(engine.active_voice_count(), before);
        assert_eq!(engine.body_xfade().expect("body xfade getter"), 90.0);
    }

    #[test]
    fn dtf0_note_off_releases_after_live_tuning_edit() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        engine
            .set_note_off_decay(100.0)
            .expect("fast release for test");
        engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        engine
            .set_tuning_generator_cents(710.0)
            .expect("live tuning edit");
        engine
            .note_off_2032(50)
            .expect("DTf0 note off after tuning edit");

        let mut left = vec![0.0f32; 96_000];
        let mut right = vec![0.0f32; 96_000];
        engine.render(&mut left, &mut right);

        assert_eq!(engine.active_voice_count(), 0);
    }

    #[test]
    fn tuning_snapshot_updates_whole_slice_and_keeps_note_off_working() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.note_on_2032(50, 0.9).expect("DTf0 note on");

        engine
            .set_tuning_snapshot("magic", 379.89, 1200.0, 293.66, 1.0, 100.0, 0.0)
            .expect("atomic tuning snapshot");

        let tuning = &engine.current_sound().expect("current sound").tuning;
        assert_eq!(tuning.temperament, "magic");
        assert_eq!(tuning.prime_limit, 1);
        assert!((tuning.generator_cents - 379.89).abs() < 1.0e-4);
        assert!((tuning.period_cents - 1200.0).abs() < 1.0e-4);
        assert!((tuning.reference_tone - 293.66).abs() < 1.0e-4);
        assert_eq!(tuning.tone_diamond, ToneDiamond::new(100.0, 0.0));

        engine
            .note_off_2032(50)
            .expect("DTf0 note off after snapshot");
    }

    #[test]
    fn tone_diamond_point_outside_the_diamond_is_refused_and_changes_nothing() {
        let mut engine = real_engine();
        engine.set_instrument("Harpsichord").expect("known instrument");
        engine.set_tone_diamond(50.0, 90.0).expect("a point inside the diamond");
        // x = 10 at y = 90 is inside the square but outside the diamond.
        assert!(matches!(
            engine.set_tone_diamond_x(10.0),
            Err(MeloSoundError::ToneDiamondOutsideDiamond { x, y, min, max })
                if x == 10.0 && y == 90.0 && min == 45.0 && max == 55.0
        ));
        assert_eq!(engine.current_sound().expect("sound").tuning.tone_diamond, ToneDiamond::new(50.0, 90.0));
        engine.set_tone_diamond(10.0, 0.0).expect("a point inside the diamond");
        assert!(matches!(
            engine.set_tone_diamond_y(90.0),
            Err(MeloSoundError::ToneDiamondOutsideDiamond { .. })
        ));
        assert!(matches!(
            engine.set_tone_diamond(10.0, 90.0),
            Err(MeloSoundError::ToneDiamondOutsideDiamond { .. })
        ));
        assert_eq!(engine.current_sound().expect("sound").tuning.tone_diamond, ToneDiamond::new(10.0, 0.0));
        // Both coordinates together move the point where one at a time cannot.
        engine.set_tone_diamond(50.0, 90.0).expect("both coordinates together");
        assert_eq!(engine.current_sound().expect("sound").tuning.tone_diamond, ToneDiamond::new(50.0, 90.0));
    }

    #[test]
    fn body_model_changes_live_state_and_rejects_unknown_model() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let before = engine.body_model().expect("body model");

        engine.set_body_model("CELLO").expect("live body model");
        assert_eq!(engine.body_model().expect("body model"), "CELLO");

        assert!(matches!(
            engine.set_body_model("NO SUCH BODY"),
            Err(MeloSoundError::UnknownBody { ref path, ref name, .. })
                if path == "body.model" && name == "NO SUCH BODY"
        ));
        assert_eq!(engine.body_model().expect("body model"), "CELLO");
        assert_ne!(before, "NO SUCH BODY");
    }

    #[test]
    fn exciter_and_mic_live_setters_update_working_state() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        let before = engine.active_voice_count();

        engine.set_exciter_mode("continuous").expect("exciter mode");
        engine.set_impact_hardness(33.0).expect("impact");
        engine.set_continuous_fade(42.0).expect("fade");
        engine.set_continuous_pitch(9.0).expect("pitch");
        engine.set_continuous_q(7.0).expect("q");
        engine.set_bow_attack_ms(12.0).expect("bow attack");
        engine.set_bow_decay_ms(34.0).expect("bow decay");
        engine.set_bow_sustain(56.0).expect("bow sustain");
        engine.set_bow_release_ms(78.0).expect("bow release");
        engine.set_noise_attack_ms(21.0).expect("noise attack");
        engine.set_noise_decay_ms(43.0).expect("noise decay");
        engine.set_noise_sustain(65.0).expect("noise sustain");
        engine.set_noise_release_ms(87.0).expect("noise release");
        engine.set_mic_gain(2.5).expect("mic gain");

        assert_eq!(engine.active_voice_count(), before);
        assert_eq!(engine.exciter_mode().expect("mode"), "continuous");
        assert_eq!(engine.impact_hardness().expect("impact"), 33.0);
        assert_eq!(engine.continuous_fade().expect("fade"), 42.0);
        assert_eq!(engine.continuous_pitch().expect("pitch"), 9.0);
        assert_eq!(engine.continuous_q().expect("q"), 7.0);
        assert_eq!(engine.bow_attack_ms().expect("bow attack"), 12.0);
        assert_eq!(engine.bow_decay_ms().expect("bow decay"), 34.0);
        assert_eq!(engine.bow_sustain().expect("bow sustain"), 56.0);
        assert_eq!(engine.bow_release_ms().expect("bow release"), 78.0);
        assert_eq!(engine.noise_attack_ms().expect("noise attack"), 21.0);
        assert_eq!(engine.noise_decay_ms().expect("noise decay"), 43.0);
        assert_eq!(engine.noise_sustain().expect("noise sustain"), 65.0);
        assert_eq!(engine.noise_release_ms().expect("noise release"), 87.0);
        assert_eq!(engine.mic_gain().expect("mic gain"), 2.5);
    }

    #[test]
    fn live_melo_sound_json_applies_custom_definition_without_mutating_catalog() {
        let mut engine = real_engine();
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let mut custom = engine.current_sound().expect("current sound").clone();
        custom.meta.name = "Browser Custom".into();
        custom.body.model = "CELLO".into();
        custom.exciter.type_name = "mic".into();
        custom.exciter.type_id = 2.0;
        custom.tuning.prime_limit = 0;
        let json = melo_sound_to_string(&custom).expect("custom json");

        engine
            .set_live_melo_sound_json(&json)
            .expect("live document apply");

        assert_eq!(engine.current_instrument(), "Browser Custom");
        assert_eq!(engine.body_model().expect("body model"), "CELLO");
        assert_eq!(engine.exciter_mode().expect("mode"), "mic");
        assert_eq!(engine.prime_limit().expect("prime limit"), 0.0);
        assert!(!engine.sounds.contains_key("Browser Custom"));
    }

    #[test]
    fn engine_caps_polyphony_at_16() {
        let mut e = real_engine();
        for i in 0..40 {
            e.note_on(110.0 + i as f32 * 7.0, 0.9);
        }
        assert!(
            e.active_voice_count() <= 16,
            "got {}",
            e.active_voice_count()
        );
    }

    #[test]
    fn body_xfade_matches_2032() {
        // p Body (traced in 2032.mxf): direct = 1 − xfade/100, body = xfade · 0.28 (RAW BodyXFade).
        let (d, b) = body_xfade_gains(20.0);
        assert!((d - 0.8).abs() < 1e-6, "direct = 1 - 20/100");
        assert!(
            (b - 5.6).abs() < 1e-6,
            "body = 20*0.28 (raw), not (20/100)*0.28"
        );
        let (d2, b2) = body_xfade_gains(100.0);
        assert!((d2 - 0.0).abs() < 1e-6 && (b2 - 28.0).abs() < 1e-6);
    }

    #[test]
    fn body_modes_preserve_source_order() {
        let b = Body {
            name: "B".into(),
            modes: vec![[300.0, 0.2, 50.0], [100.0, 0.9, 40.0], [200.0, 0.5, 60.0]],
        };
        let freqs: Vec<f32> = body_modes(&b).iter().map(|m| m.freq_hz).collect();
        // A sort-by-gain would reorder to 100,200,300; source order must be preserved.
        assert_eq!(freqs, vec![300.0, 100.0, 200.0]);
    }

    #[test]
    fn motion_dynamics_macro_changes_held_sound_without_retuning_f0() {
        let mut base = real_engine();
        let mut expressive = real_engine();
        for engine in [&mut base, &mut expressive] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }
        let before_f0 = expressive.core.voice_f0(0).expect("held voice f0");

        let mut scratch_l = vec![0.0f32; 2048];
        let mut scratch_r = vec![0.0f32; 2048];
        base.render(&mut scratch_l, &mut scratch_r);
        expressive.render(&mut scratch_l, &mut scratch_r);
        expressive
            .set_dynamics_macro(1.0)
            .expect("motion dynamics macro");

        assert_eq!(
            expressive.core.voice_f0(0).expect("held voice f0"),
            before_f0
        );

        let mut base_l = vec![0.0f32; 4096];
        let mut base_r = vec![0.0f32; 4096];
        let mut expressive_l = vec![0.0f32; 4096];
        let mut expressive_r = vec![0.0f32; 4096];
        base.render(&mut base_l, &mut base_r);
        expressive.render(&mut expressive_l, &mut expressive_r);
        let diff = base_l
            .iter()
            .zip(expressive_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        assert!(
            diff > 1.0e-5,
            "dynamics macro should change held sound, diff {diff}"
        );
    }

    #[test]
    fn motion_vibrato_intensity_changes_held_voice_without_recomputing_modes() {
        let mut base = real_engine();
        let mut expressive = real_engine();
        for engine in [&mut base, &mut expressive] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }
        let before_f0 = expressive.core.voice_f0(0).expect("held voice f0");
        expressive
            .set_motion_vibrato_intensity(1.0)
            .expect("motion vibrato intensity");

        assert_eq!(expressive.active_voice_count(), 1);
        assert_eq!(
            expressive.core.voice_f0(0).expect("held voice f0"),
            before_f0
        );

        let mut base_l = vec![0.0f32; 24_000];
        let mut base_r = vec![0.0f32; 24_000];
        let mut expressive_l = vec![0.0f32; 24_000];
        let mut expressive_r = vec![0.0f32; 24_000];
        base.render(&mut base_l, &mut base_r);
        expressive.render(&mut expressive_l, &mut expressive_r);
        let diff = base_l
            .iter()
            .zip(expressive_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        assert!(
            diff > 0.01,
            "vibrato intensity should change held render, diff {diff}"
        );
    }

    #[test]
    fn tremolo_intensity_creates_global_amplitude_modulation() {
        let mut dry = real_engine();
        let mut tremolo = real_engine();
        for engine in [&mut dry, &mut tremolo] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.set_reverb_mix(0.0).expect("dry reverb mix");
            engine.note_on_2032(50, 0.9).expect("DTf0 note on");
        }
        tremolo
            .set_tremolo_intensity(1.0)
            .expect("motion tremolo intensity");

        let mut dry_l = vec![0.0f32; 48_000];
        let mut dry_r = vec![0.0f32; 48_000];
        let mut tremolo_l = vec![0.0f32; 48_000];
        let mut tremolo_r = vec![0.0f32; 48_000];
        dry.render(&mut dry_l, &mut dry_r);
        tremolo.render(&mut tremolo_l, &mut tremolo_r);

        let diff = dry_l
            .iter()
            .zip(tremolo_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let tremolo_rms = tremolo_l
            .chunks(1024)
            .take(30)
            .map(stereo_block_abs)
            .collect::<Vec<_>>();
        let min = tremolo_rms.iter().copied().fold(f32::INFINITY, f32::min);
        let max = tremolo_rms.iter().copied().fold(0.0f32, f32::max);

        assert!(
            diff > 0.01,
            "tremolo should change the rendered signal, diff {diff}"
        );
        assert!(
            max > min * 1.4,
            "tremolo should create block-level amplitude motion, min {min}, max {max}"
        );
    }

    #[test]
    fn a_stated_state_gives_the_pitch_sound_production_states() {
        // One calculation (`KERN-019`): the pitch of a note under a stated
        // state is the pitch the sound-production component (`ModalEngine`)
        // states for it in that state, bit for bit: the `f0_hz` of its
        // note-on reply and its own `note_frequency`. A Blue Axis bend is a
        // transitory effect and is part of neither; the voice alone sounds it.
        let mut engine = real_engine();
        let mut bent = 0;
        for (tone_diamond_y, blue_axis) in [(0.0, 0.0), (60.0, 0.0), (-40.0, 0.35), (100.0, -1.0)] {
            engine.set_tone_diamond_x(50.0).unwrap();
            engine.set_tone_diamond_y(tone_diamond_y).unwrap();
            engine.set_blue_axis(blue_axis).unwrap();
            let sound = engine.current_sound().unwrap();
            let tuning = sound.tuning.clone();
            let ji_map = engine.dtf0_map_for(sound).unwrap().clone();
            for note in 30u16..90 {
                let (j, k) = dt_tuning::dtf0_jk_pair_2032(note).unwrap();
                let sounded = engine.note_on_2032_with_sounding_pitch(note, 0.8).unwrap();
                engine.all_off();
                let stated = note_frequency(i32::from(j), i32::from(k), &tuning, &ji_map).unwrap();
                let context = format!("note {note} at Tone Diamond y {tone_diamond_y}, Blue Axis {blue_axis}");
                assert_eq!(stated.frequency_hz.to_bits(), sounded.trace.f0_hz.to_bits(), "{context}");
                assert_eq!(
                    stated.frequency_hz.to_bits(),
                    engine.note_frequency(i32::from(j), i32::from(k)).unwrap().to_bits(),
                    "{context}"
                );
                assert_eq!(stated.tuned_cents, sounded.trace.cents_total);
                assert_eq!(stated.tempered_cents, sounded.trace.regular_cents);
                if sounded.f0_hz != sounded.trace.f0_hz {
                    bent += 1;
                }
            }
        }
        assert!(bent > 0, "the grid bends some voices");
    }

    #[test]
    fn a_stated_frequency_refuses_a_lattice_position_out_of_range() {
        let tuning = real_engine().current_sound().unwrap().tuning.clone();
        let ji_map = syntonic().ji_map().unwrap();
        assert!(matches!(
            note_frequency(40_000, 0, &tuning, &ji_map),
            Err(MeloSoundError::LatticeOutOfRange { name: "n_per", value: 40_000, .. })
        ));
    }

    #[test]
    fn stated_partials_are_the_modes_sound_production_places() {
        let engine = real_engine();
        let mut checked = 0;
        for sound in engine.sounds.values() {
            let temperament = temp_for_in(&engine.temps, sound).expect("its temperament");
            let modes = string_modes(sound, temperament, 220.0, MAX_MODES, f32::INFINITY);
            let mut scratch = StringModeScratch::with_capacity(MAX_MODES);
            let mut shaped = Vec::with_capacity(dt_tuning::PARTIALS_2032.len());
            note_partials(
                220.0,
                &sound.tuning,
                temperament,
                Some(&PartialShaping::of(sound)),
                &mut scratch,
                &mut shaped,
            );
            assert_eq!(shaped.len(), modes.len(), "{}", sound.meta.name);
            for (partial, mode) in shaped.iter().zip(&modes) {
                assert_eq!(partial.frequency_hz.to_bits(), mode.freq_hz.to_bits());
                assert_eq!(partial.gain.map(f32::to_bits), Some(mode.gain.to_bits()));
                assert_eq!(partial.decay_rate_hz.map(f32::to_bits), Some(mode.rate_hz.to_bits()));
                assert_eq!(
                    Some(partial.n_per),
                    temperament.partials.n_period[partial.partial - 1]
                );
                assert_eq!(
                    Some(partial.n_gen),
                    temperament.partials.n_generator[partial.partial - 1]
                );
            }
            // Without a sound's settings the same partials come back, with
            // their positions and frequencies and nothing else.
            let mut placed = Vec::with_capacity(dt_tuning::PARTIALS_2032.len());
            note_partials(220.0, &sound.tuning, temperament, None, &mut scratch, &mut placed);
            assert_eq!(placed.len(), shaped.len());
            for (bare, full) in placed.iter().zip(&shaped) {
                assert_eq!(bare.partial, full.partial);
                assert_eq!(bare.frequency_hz.to_bits(), full.frequency_hz.to_bits());
                assert_eq!((bare.gain, bare.decay_rate_hz), (None, None));
            }
            checked += 1;
        }
        assert!(checked >= 30);
    }

    fn stereo_block_abs(block: &[f32]) -> f32 {
        block.iter().map(|sample| sample.abs()).sum::<f32>() / block.len().max(1) as f32
    }
}
