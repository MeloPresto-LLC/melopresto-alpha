//! WASM bridge for the MeloPresto button-field.
//!
//! Exposes the stable `melo-api` surface to JavaScript, so the button-field UI
//! can call the Rust model directly instead of reimplementing it inline. This
//! is the end-to-end proof-of-concept for the Rust -> web pipeline.

#![allow(non_snake_case)]

use wasm_bindgen::prelude::*;

/// Why a call failed. JavaScript receives it as an `Error` whose `message`
/// is the message. A refusal from `melo-api` also has `code` (the code text,
/// for example `layout.pane.out_of_range`) and `fields` (an object); a
/// sentence this binding writes itself (text it cannot read as JSON) has
/// neither.
#[derive(Debug, PartialEq)]
pub struct WasmError {
    message: String,
    coded: Option<melo_api::ApiError>,
}

impl WasmError {
    /// The message, as JavaScript reads it from `error.message`.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The `melo-api` refusal, when the Kernel refused.
    pub fn api_error(&self) -> Option<&melo_api::ApiError> {
        self.coded.as_ref()
    }
}

impl From<melo_api::ApiError> for WasmError {
    fn from(error: melo_api::ApiError) -> Self {
        Self { message: error.message().to_string(), coded: Some(error) }
    }
}

impl From<String> for WasmError {
    fn from(message: String) -> Self {
        Self { message, coded: None }
    }
}

impl From<&str> for WasmError {
    fn from(message: &str) -> Self {
        Self::from(message.to_string())
    }
}

impl From<WasmError> for JsValue {
    fn from(error: WasmError) -> Self {
        let thrown = js_sys::Error::new(&error.message);
        if let Some(coded) = &error.coded {
            let fields = js_sys::JSON::parse(&coded.fields_json())
                .unwrap_or_else(|_| js_sys::Object::new().into());
            let _ = js_sys::Reflect::set(&thrown, &JsValue::from_str("code"), &JsValue::from_str(coded.code_text()));
            let _ = js_sys::Reflect::set(&thrown, &JsValue::from_str("fields"), &fields);
        }
        thrown.into()
    }
}

/// Canonical song reader shared with native applications.
#[wasm_bindgen]
pub fn song_validate_json(input: &str) -> Result<String, WasmError> {
    melo_api::song_validate_json(input).map_err(WasmError::from)
}

fn library_catalog(library_json: &str) -> Result<melo_api::MeloSoundCatalog, WasmError> {
    let library = melo_api::read_sound_library_text(library_json)?;
    let named = library
        .sounds
        .iter()
        .map(|(file_name, text)| (file_name.as_str(), text.as_str()))
        .collect::<Vec<_>>();
    melo_api::MeloSoundCatalog::from_json_sounds(&named).map_err(WasmError::from)
}

/// The pack-dependent display label for the note class at coordinate `nGen`.
/// Errors (throws in JS) if `nGen` is outside the MeloPresto scope [-17, +17] or the
/// pack id is unknown.
#[wasm_bindgen]
pub fn note_class_display_label(nGen: i32, pack_id: &str) -> Result<String, WasmError> {
    melo_api::note_class_display_label(nGen, pack_id).map_err(WasmError::from)
}

/// The display label of the note at lattice point `(nPer, nGen)`: the pack's
/// class label followed by the octave number as a subscript with a subscript
/// minus sign (`Re₀`, `Fa₋₂`). Errors (throws in JS) on an out-of-scope `nGen`,
/// an octave outside `i32` range, or an unknown pack id.
#[wasm_bindgen]
pub fn note_name_display_label(nPer: i32, nGen: i32, pack_id: &str) -> Result<String, WasmError> {
    melo_api::note_name_display_label(nPer, nGen, pack_id).map_err(WasmError::from)
}

/// Whether the note class at `nGen` is diatonic (a natural; nGen in [-3, +3]).
#[wasm_bindgen]
pub fn is_diatonic(nGen: i32) -> bool {
    melo_api::is_diatonic(nGen)
}

/// The octave number of the lattice point `(nPer, nGen)`. Errors on an
/// out-of-scope `nGen` or coordinates whose octave leaves `i32` range.
#[wasm_bindgen]
pub fn octave_number(nPer: i32, nGen: i32) -> Result<i32, WasmError> {
    melo_api::octave_number(nPer, nGen).map_err(WasmError::from)
}

/// The note of note class `n_gen` in octave `octave`, as JSON
/// `{"nPer": .., "nGen": ..}` (`melo_api::note_for_class_octave_json`). Errors
/// (throws in JS) on an out-of-scope `n_gen` or an octave whose note leaves
/// `i32` range.
#[wasm_bindgen]
pub fn note_for_class_octave_json(n_gen: i32, octave: i32) -> Result<String, WasmError> {
    melo_api::note_for_class_octave_json(n_gen, octave).map_err(WasmError::from)
}

/// The octave offset contributed by the `nGen` coordinate alone.
#[wasm_bindgen]
pub fn octave_offset(nGen: i32) -> i32 {
    melo_api::octave_offset(nGen)
}

/// The lattice point at a row and column of the note layout, as JSON
/// `{"nPer": .., "nGen": ..}` (`melo_api::wicki_layout_lattice_point`).
#[wasm_bindgen]
pub fn wicki_layout_lattice_point_json(row: i32, column: i32) -> Result<String, WasmError> {
    serde_json::to_string(&melo_api::wicki_layout_lattice_point(row, column)?)
        .map_err(|e| WasmError::from(e.to_string()))
}

/// The jammer button-field for a pane: canonical button outlines at the
/// Kernel's spacing for the given fingertip width (`melo_api::whobawi_pane_layout_json`).
#[wasm_bindgen]
pub fn whobawi_pane_layout_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    anchor_n_gen: i32,
    anchor_octave: i32,
) -> Result<String, WasmError> {
    melo_api::whobawi_pane_layout_json(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        anchor_n_gen,
        anchor_octave,
    ).map_err(WasmError::from)
}

/// The view anchors at which `whobawi_pane_layout_json` shows every note of
/// `notes_json` on the pane (`melo_api::whobawi_pane_view_anchors_for_notes_json`).
#[wasm_bindgen]
pub fn whobawi_pane_view_anchors_for_notes_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    notes_json: &str,
) -> Result<String, WasmError> {
    melo_api::whobawi_pane_view_anchors_for_notes_json(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        notes_json,
    ).map_err(WasmError::from)
}

/// The notes a fingertip sounds when the centre of its touch is at `(x, y)`
/// on a layout from `whobawi_pane_layout_json` (`melo_api::whobawi_touch_hits_json`).
#[wasm_bindgen]
pub fn whobawi_touch_hits_json(layout_json: &str, x: f64, y: f64) -> Result<String, WasmError> {
    melo_api::whobawi_touch_hits_json(layout_json, x, y).map_err(WasmError::from)
}

/// Every universal default as one JSON object (`melo_api::universal_defaults_json`).
#[wasm_bindgen]
pub fn universal_defaults_json() -> String {
    melo_api::universal_defaults_json()
}

/// The bundled note-label pack ids, in display order.
#[wasm_bindgen]
pub fn note_label_pack_ids() -> Vec<String> {
    melo_api::note_label_pack_ids()
}

/// MeloPresto Sound catalog entries of the given library text, as JSON. The
/// library text has the form [`WasmModalEngine::new`] takes.
#[wasm_bindgen]
pub fn melo_sound_catalog_entries_json(library_json: &str) -> Result<String, WasmError> {
    let catalog = library_catalog(library_json)?;
    serde_json::to_string(catalog.entries()).map_err(|e| WasmError::from(e.to_string()))
}

/// Full MeloPresto Sound DTOs of the given library text, as JSON.
#[wasm_bindgen]
pub fn melo_sound_catalog_sounds_json(library_json: &str) -> Result<String, WasmError> {
    let catalog = library_catalog(library_json)?;
    serde_json::to_string(catalog.sounds()).map_err(|e| WasmError::from(e.to_string()))
}

/// One full MeloPresto Sound DTO of the given library text, as JSON.
#[wasm_bindgen]
pub fn melo_sound_preset_json(library_json: &str, name: &str) -> Result<String, WasmError> {
    let catalog = library_catalog(library_json)?;
    let sound = catalog
        .get_sound(name)
        .ok_or_else(|| WasmError::from(format!("unknown MeloPresto Sound preset: {name}")))?;
    serde_json::to_string(sound).map_err(|e| WasmError::from(e.to_string()))
}

/// Parse canonical MeloPresto Sound JSON through `melo-api` and return DTO JSON.
#[wasm_bindgen]
pub fn melo_sound_import_json_to_dto_json(contents: &str) -> Result<String, WasmError> {
    let dto = melo_api::read_melo_sound_json_str(contents)?;
    serde_json::to_string(&dto).map_err(|e| WasmError::from(e.to_string()))
}

/// Parse DTO JSON and export normalized canonical MeloPresto Sound JSON through `melo-api`.
#[wasm_bindgen]
pub fn melo_sound_export_json_from_dto_json(dto_json: &str) -> Result<String, WasmError> {
    let dto =
        serde_json::from_str::<melo_api::MeloSoundDto>(dto_json).map_err(|e| WasmError::from(e.to_string()))?;
    melo_api::write_melo_sound_json_string(&dto).map_err(WasmError::from)
}

/// Validate canonical MeloPresto Sound JSON through `melo-api`, returning diagnostic JSON.
#[wasm_bindgen]
pub fn melo_sound_validate_json(contents: &str) -> Result<String, WasmError> {
    let dto = melo_api::read_melo_sound_json_str(contents)?;
    match melo_api::validate_melo_sound(&dto) {
        Ok(()) => Ok("[]".to_string()),
        Err(diagnostics) => serde_json::to_string(&diagnostics).map_err(|e| WasmError::from(e.to_string())),
    }
}

/// The configuration of a newly authored staff, as JSON
/// (`melo_api::melo_staff_default_configuration_v3_json`).
#[wasm_bindgen]
pub fn melo_staff_default_configuration_v3_json() -> Result<String, WasmError> {
    melo_api::melo_staff_default_configuration_v3_json().map_err(WasmError::from)
}

/// The initial reference of a newly authored composition, as JSON
/// (`melo_api::melo_staff_default_reference_timeline_v1_json`).
#[wasm_bindgen]
pub fn melo_staff_default_reference_timeline_v1_json() -> Result<String, WasmError> {
    melo_api::melo_staff_default_reference_timeline_v1_json().map_err(WasmError::from)
}

/// A staff request assembled from configurations, a reference timeline and a
/// score time, each as JSON (`melo_api::melo_staff_request_v3_json`).
#[wasm_bindgen]
pub fn melo_staff_request_v3_json(configurations_json: &str, timeline_json: &str, at_json: &str) -> Result<String, WasmError> {
    melo_api::melo_staff_request_v3_json(configurations_json, timeline_json, at_json).map_err(WasmError::from)
}

/// A staff state's generator and period widths in cents and its Reference
/// Pitch frequency in hertz, as JSON (`melo_api::melo_staff_state_v1_staff_metrics_json`).
#[wasm_bindgen]
pub fn melo_staff_state_v1_staff_metrics_json(state_json: &str) -> Result<String, WasmError> {
    melo_api::melo_staff_state_v1_staff_metrics_json(state_json).map_err(WasmError::from)
}

#[wasm_bindgen]
/// The 2032 note number at lattice position `(nPer, nGen)`, or `undefined`
/// when the 2032 note table holds no note there.
pub fn dtf0_note_for_period_generator(nPer: i16, nGen: i16) -> Option<u16> {
    melo_api::dtf0_note_for_period_generator(nPer, nGen)
}

#[wasm_bindgen]
pub struct WasmRealtimePlatformSession {
    inner: melo_api::RealtimePlatformSession,
}

#[wasm_bindgen]
impl WasmRealtimePlatformSession {
    #[wasm_bindgen(constructor)]
    pub fn new(max_voices: usize, queue_capacity: usize) -> Result<Self, WasmError> {
        Ok(Self {
            inner: melo_api::RealtimePlatformSession::new(max_voices, queue_capacity)
                .map_err(WasmError::from)?,
        })
    }

    pub fn connect(&mut self, route: &str, mode: &str) -> Result<(), WasmError> {
        self.inner
            .connect(route, wasm_output_mode(mode)?)
            .map_err(WasmError::from)
    }

    pub fn start_voice(
        &mut self,
        voice_id: u64,
        note_on_packets_json: &str,
        note_off_packets_json: &str,
    ) -> Result<(), WasmError> {
        self.inner
            .start_voice(melo_api::PreparedPlatformVoice {
                voice_id,
                note_on_packets: wasm_packet_groups(note_on_packets_json)?,
                note_off_packets: wasm_packet_groups(note_off_packets_json)?,
            })
            .map_err(WasmError::from)
    }

    pub fn end_voice(&mut self, voice_id: u64) -> Result<(), WasmError> {
        self.inner
            .end_voice(voice_id)
            .map_err(WasmError::from)
    }

    pub fn take_next_json(&mut self) -> Result<Option<String>, WasmError> {
        self.inner
            .take_next()
            .map(|dispatch| serde_json::to_string(&dispatch).map_err(|error| WasmError::from(error.to_string())))
            .transpose()
    }

    pub fn reset_json(&mut self) -> Result<String, WasmError> {
        serde_json::to_string(
            &self
                .inner
                .reset()
                .map_err(WasmError::from)?,
        )
        .map_err(|error| WasmError::from(error.to_string()))
    }

    pub fn disconnect(&mut self) {
        self.inner.disconnect();
    }
}

fn wasm_packet_groups(json: &str) -> Result<Vec<Vec<u8>>, WasmError> {
    serde_json::from_str(json).map_err(|error| WasmError::from(error.to_string()))
}

fn wasm_output_mode(value: &str) -> Result<melo_api::OutputModeName, WasmError> {
    match value {
        "native_midi2" => Ok(melo_api::OutputModeName::NativeMidi2),
        "legacy_midi2" => Ok(melo_api::OutputModeName::LegacyMidi2),
        "legacy_midi1_mpe" => Ok(melo_api::OutputModeName::LegacyMidi1Mpe),
        "legacy_midi1_mts" => Ok(melo_api::OutputModeName::LegacyMidi1Mts),
        "legacy_midi1_basic" => Ok(melo_api::OutputModeName::LegacyMidi1Basic),
        "native_osc" => Ok(melo_api::OutputModeName::NativeOsc),
        "legacy_osc_mapped" => Ok(melo_api::OutputModeName::LegacyOscMapped),
        _ => Err(WasmError::from("unknown output mode")),
    }
}

#[wasm_bindgen]
pub struct WasmModalEngine {
    inner: melo_api::ModalEngine,
}

#[wasm_bindgen]
impl WasmModalEngine {
    /// Builds a sound engine from the sound library the application hands over.
    ///
    /// `library_json` is one JSON text:
    /// `{"temperaments": [text, ...], "bodies": [text, ...], "sounds": [{"file_name": name, "text": text}, ...]}`.
    /// Each `text` is the whole text of one library file, unchanged: a
    /// temperament file, a body file, or a MeloPresto Sound file with its file
    /// name. The engine holds no library of its own. The SDK's copy of the
    /// MeloPresto library in this form is the generated script
    /// `sdk/web/melo-sound/melo_sound_library_text.js`, which sets
    /// `globalThis.MELO_SOUND_LIBRARY_JSON`.
    #[wasm_bindgen(constructor)]
    pub fn new(library_json: &str) -> Result<WasmModalEngine, WasmError> {
        Ok(Self {
            inner: melo_api::ModalEngine::from_library_text(library_json)?,
        })
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) -> Result<(), WasmError> {
        self.inner.set_sample_rate(sample_rate).map_err(WasmError::from)
    }

    pub fn set_master(&mut self, gain: f32) -> Result<(), WasmError> {
        self.inner.set_master(gain).map_err(WasmError::from)
    }

    pub fn instruments_json(&self) -> Result<String, WasmError> {
        serde_json::to_string(self.inner.instruments()).map_err(|e| WasmError::from(e.to_string()))
    }

    pub fn current_instrument(&self) -> String {
        self.inner.current_instrument().to_string()
    }

    pub fn set_instrument(&mut self, name: &str) -> Result<(), WasmError> {
        self.inner.set_instrument(name).map_err(WasmError::from)
    }

    pub fn set_live_melo_sound_json(&mut self, json: &str) -> Result<(), WasmError> {
        self.inner.set_live_melo_sound_json(json).map_err(WasmError::from)
    }

    pub fn body_model(&self) -> Result<String, WasmError> {
        self.inner.body_model().map_err(WasmError::from)
    }

    pub fn set_body_model(&mut self, value: &str) -> Result<(), WasmError> {
        self.inner.set_body_model(value).map_err(WasmError::from)
    }

    /// Prepare through the same exact snapshot adapter as the native instrument.
    pub fn prepare_realtime_snapshot_json(&mut self,json:&str)->Result<String, WasmError> {
        let requested:melo_api::DtSnapshotDto=serde_json::from_str(json).map_err(|e|WasmError::from(e.to_string()))?;
        let requested=melo_api::validate_realtime_snapshot(requested)?;
        let actual=melo_api::prepare_modal_realtime_snapshot(&mut self.inner,requested.clone())?;
        melo_api::verify_prepared_realtime_snapshot(&requested,&actual)?;
        serde_json::to_string(&actual).map_err(|e|WasmError::from(e.to_string()))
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
    ) -> Result<(), WasmError> {
        self.inner.set_tuning_snapshot(
            temperament,
            generator_cents,
            period_cents,
            reference_tone,
            prime_limit,
            tone_diamond_x,
            tone_diamond_y,
        ).map_err(WasmError::from)
    }

    pub fn brightness(&self) -> Result<f32, WasmError> {
        self.inner.brightness().map_err(WasmError::from)
    }

    pub fn set_brightness(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_brightness(value).map_err(WasmError::from)
    }

    pub fn arousal(&self) -> Result<f32, WasmError> {
        self.inner.arousal().map_err(WasmError::from)
    }

    pub fn set_arousal(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_arousal(value).map_err(WasmError::from)
    }

    pub fn material(&self) -> Result<f32, WasmError> {
        self.inner.material().map_err(WasmError::from)
    }

    pub fn set_material(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_material(value).map_err(WasmError::from)
    }

    pub fn decay(&self) -> Result<f32, WasmError> {
        self.inner.decay().map_err(WasmError::from)
    }

    pub fn set_decay(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_decay(value).map_err(WasmError::from)
    }

    pub fn note_off_decay(&self) -> Result<f32, WasmError> {
        self.inner.note_off_decay().map_err(WasmError::from)
    }

    pub fn set_note_off_decay(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_note_off_decay(value).map_err(WasmError::from)
    }

    pub fn pluck_position(&self) -> Result<f32, WasmError> {
        self.inner.pluck_position().map_err(WasmError::from)
    }

    pub fn set_pluck_position(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_pluck_position(value).map_err(WasmError::from)
    }

    pub fn pluck_size(&self) -> Result<f32, WasmError> {
        self.inner.pluck_size().map_err(WasmError::from)
    }

    pub fn set_pluck_size(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_pluck_size(value).map_err(WasmError::from)
    }

    pub fn exciter_mode(&self) -> Result<String, WasmError> {
        self.inner.exciter_mode().map_err(WasmError::from)
    }

    pub fn set_exciter_mode(&mut self, value: &str) -> Result<(), WasmError> {
        self.inner.set_exciter_mode(value).map_err(WasmError::from)
    }

    pub fn impact_hardness(&self) -> Result<f32, WasmError> {
        self.inner.impact_hardness().map_err(WasmError::from)
    }

    pub fn set_impact_hardness(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_impact_hardness(value).map_err(WasmError::from)
    }

    pub fn continuous_fade(&self) -> Result<f32, WasmError> {
        self.inner.continuous_fade().map_err(WasmError::from)
    }

    pub fn set_continuous_fade(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_continuous_fade(value).map_err(WasmError::from)
    }

    pub fn continuous_pitch(&self) -> Result<f32, WasmError> {
        self.inner.continuous_pitch().map_err(WasmError::from)
    }

    pub fn set_continuous_pitch(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_continuous_pitch(value).map_err(WasmError::from)
    }

    pub fn continuous_q(&self) -> Result<f32, WasmError> {
        self.inner.continuous_q().map_err(WasmError::from)
    }

    pub fn set_continuous_q(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_continuous_q(value).map_err(WasmError::from)
    }

    pub fn bow_attack_ms(&self) -> Result<f32, WasmError> {
        self.inner.bow_attack_ms().map_err(WasmError::from)
    }

    pub fn set_bow_attack_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_bow_attack_ms(value).map_err(WasmError::from)
    }

    pub fn bow_decay_ms(&self) -> Result<f32, WasmError> {
        self.inner.bow_decay_ms().map_err(WasmError::from)
    }

    pub fn set_bow_decay_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_bow_decay_ms(value).map_err(WasmError::from)
    }

    pub fn bow_sustain(&self) -> Result<f32, WasmError> {
        self.inner.bow_sustain().map_err(WasmError::from)
    }

    pub fn set_bow_sustain(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_bow_sustain(value).map_err(WasmError::from)
    }

    pub fn bow_release_ms(&self) -> Result<f32, WasmError> {
        self.inner.bow_release_ms().map_err(WasmError::from)
    }

    pub fn set_bow_release_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_bow_release_ms(value).map_err(WasmError::from)
    }

    pub fn noise_attack_ms(&self) -> Result<f32, WasmError> {
        self.inner.noise_attack_ms().map_err(WasmError::from)
    }

    pub fn set_noise_attack_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_noise_attack_ms(value).map_err(WasmError::from)
    }

    pub fn noise_decay_ms(&self) -> Result<f32, WasmError> {
        self.inner.noise_decay_ms().map_err(WasmError::from)
    }

    pub fn set_noise_decay_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_noise_decay_ms(value).map_err(WasmError::from)
    }

    pub fn noise_sustain(&self) -> Result<f32, WasmError> {
        self.inner.noise_sustain().map_err(WasmError::from)
    }

    pub fn set_noise_sustain(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_noise_sustain(value).map_err(WasmError::from)
    }

    pub fn noise_release_ms(&self) -> Result<f32, WasmError> {
        self.inner.noise_release_ms().map_err(WasmError::from)
    }

    pub fn set_noise_release_ms(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_noise_release_ms(value).map_err(WasmError::from)
    }

    pub fn mic_gain(&self) -> Result<f32, WasmError> {
        self.inner.mic_gain().map_err(WasmError::from)
    }

    pub fn set_mic_gain(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_mic_gain(value).map_err(WasmError::from)
    }

    pub fn body_xfade(&self) -> Result<f32, WasmError> {
        self.inner.body_xfade().map_err(WasmError::from)
    }

    pub fn set_body_xfade(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_body_xfade(value).map_err(WasmError::from)
    }

    pub fn reverb_mix(&self) -> Result<f32, WasmError> {
        self.inner.reverb_mix().map_err(WasmError::from)
    }

    pub fn set_reverb_mix(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_reverb_mix(value).map_err(WasmError::from)
    }

    pub fn reverb_room_size(&self) -> Result<f32, WasmError> {
        self.inner.reverb_room_size().map_err(WasmError::from)
    }

    pub fn set_reverb_room_size(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_reverb_room_size(value).map_err(WasmError::from)
    }

    pub fn reverb_damping(&self) -> Result<f32, WasmError> {
        self.inner.reverb_damping().map_err(WasmError::from)
    }

    pub fn set_reverb_damping(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_reverb_damping(value).map_err(WasmError::from)
    }

    pub fn output_volume(&self) -> Result<f32, WasmError> {
        self.inner.output_volume().map_err(WasmError::from)
    }

    pub fn set_output_volume(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_output_volume(value).map_err(WasmError::from)
    }

    pub fn vibrato_amount(&self) -> Result<f32, WasmError> {
        self.inner.vibrato_amount().map_err(WasmError::from)
    }

    pub fn set_vibrato_amount(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_vibrato_amount(value).map_err(WasmError::from)
    }

    pub fn vibrato_attack(&self) -> Result<f32, WasmError> {
        self.inner.vibrato_attack().map_err(WasmError::from)
    }

    pub fn set_vibrato_attack(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_vibrato_attack(value).map_err(WasmError::from)
    }

    pub fn vibrato_speed(&self) -> Result<f32, WasmError> {
        self.inner.vibrato_speed().map_err(WasmError::from)
    }

    pub fn set_vibrato_speed(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_vibrato_speed(value).map_err(WasmError::from)
    }

    pub fn tuning_generator_cents(&self) -> Result<f32, WasmError> {
        self.inner.tuning_generator_cents().map_err(WasmError::from)
    }

    pub fn set_tuning_generator_cents(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_tuning_generator_cents(value).map_err(WasmError::from)
    }

    pub fn tuning_period_cents(&self) -> Result<f32, WasmError> {
        self.inner.tuning_period_cents().map_err(WasmError::from)
    }

    pub fn set_tuning_period_cents(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_tuning_period_cents(value).map_err(WasmError::from)
    }

    pub fn tuning_reference_tone(&self) -> Result<f32, WasmError> {
        self.inner.tuning_reference_tone().map_err(WasmError::from)
    }

    pub fn set_tuning_reference_tone(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_tuning_reference_tone(value).map_err(WasmError::from)
    }

    pub fn prime_limit(&self) -> Result<f32, WasmError> {
        self.inner.prime_limit().map_err(WasmError::from)
    }

    pub fn set_prime_limit(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_prime_limit(value).map_err(WasmError::from)
    }

    pub fn tone_diamond_x(&self) -> Result<f32, WasmError> {
        self.inner.tone_diamond_x().map_err(WasmError::from)
    }

    pub fn set_tone_diamond_x(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_tone_diamond_x(value).map_err(WasmError::from)
    }

    pub fn tone_diamond_y(&self) -> Result<f32, WasmError> {
        self.inner.tone_diamond_y().map_err(WasmError::from)
    }

    pub fn set_tone_diamond_y(&mut self, value: f32) -> Result<(), WasmError> {
        self.inner.set_tone_diamond_y(value).map_err(WasmError::from)
    }

    pub fn set_tone_diamond(&mut self, x: f32, y: f32) -> Result<(), WasmError> {
        self.inner.set_tone_diamond(x, y).map_err(WasmError::from)
    }

    pub fn set_param_f32(&mut self, id: &str, value: f32) -> Result<(), WasmError> {
        self.inner.set_param_f32(id, value).map_err(WasmError::from)
    }

    pub fn get_param_f32(&self, id: &str) -> Result<f32, WasmError> {
        self.inner.get_param_f32(id).map_err(WasmError::from)
    }

    pub fn param_schema_json(&self) -> Result<String, WasmError> {
        self.inner.param_schema_json().map_err(WasmError::from)
    }

    pub fn active_voice_count(&self) -> usize {
        self.inner.active_voice_count()
    }

    pub fn note_on_2032(&mut self, note: u16, velocity: f32) -> Result<String, WasmError> {
        let out = self.inner.note_on_2032_auto(note, velocity)?;
        serde_json::to_string(&out).map_err(|e| WasmError::from(e.to_string()))
    }

    /// `melo_api::ModalEngine::note_frequency`.
    pub fn note_frequency(&self, nPer: i32, nGen: i32) -> Result<f64, WasmError> {
        self.inner.note_frequency(nPer, nGen).map_err(WasmError::from)
    }

    pub fn note_off_2032(&mut self, note: u16) -> Result<String, WasmError> {
        let out = self.inner.note_off_2032_auto(note)?;
        serde_json::to_string(&out).map_err(|e| WasmError::from(e.to_string()))
    }

    pub fn all_off(&mut self) {
        self.inner.all_off();
    }

    pub fn render_interleaved(&mut self, frames: usize) -> Vec<f32> {
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        self.inner.render_stereo(&mut left, &mut right);
        let mut interleaved = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            interleaved.push(left[i]);
            interleaved.push(right[i]);
        }
        interleaved
    }

    pub fn render_stereo_into(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.inner.render_stereo(left, right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kernel_refusal_keeps_its_code_and_fields_and_a_binding_sentence_has_none() {
        let refused = whobawi_pane_layout_json(f64::NAN, 700.0, 4.0, 18.0, false, 0, 0).unwrap_err();
        assert_eq!(refused.message(), "Invalid instrument dimensions or finger calibration");
        let api = refused.api_error().expect("a melo-api refusal");
        assert_eq!(api.code_text(), "layout.pane.not_finite");
        assert_eq!(api.fields_json(), r#"{"name":"width"}"#);
        let own = WasmError::from("library text: \"sounds\" must be a list");
        assert!(own.api_error().is_none());
    }

    #[test]
    fn the_view_anchors_for_notes_are_melo_api_s_reply_and_refusal_unchanged() {
        for (mirrored, notes) in [(false, "[]"), (true, r#"[{"nPer":0,"nGen":0},{"nPer":-1,"nGen":3}]"#)] {
            assert_eq!(
                whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, mirrored, notes).unwrap(),
                melo_api::whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, mirrored, notes)
                    .unwrap()
            );
        }
        let refused = whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, false, "{").unwrap_err();
        assert_eq!(refused.api_error().expect("a melo-api refusal").code_text(), "layout.pane_notes.unreadable");
    }

    #[test]
    fn the_note_of_a_class_in_an_octave_is_melo_api_s_reply_unchanged() {
        for n_gen in [-17, -2, 0, 3, 17] {
            for octave in [-1, 0, 2] {
                assert_eq!(
                    note_for_class_octave_json(n_gen, octave).unwrap(),
                    melo_api::note_for_class_octave_json(n_gen, octave).unwrap()
                );
            }
        }
        assert_eq!(note_for_class_octave_json(-2, 0).unwrap(), r#"{"nPer":1,"nGen":-2}"#);
        let refused = note_for_class_octave_json(18, 0).unwrap_err();
        assert!(refused.api_error().is_some());
    }

    /// The library text read from `Sounds/library`, files in file-name order within each kind.
    fn library_json() -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let files = |kind: &str| {
            let mut names = std::fs::read_dir(root.join(kind))
                .expect("library directory")
                .map(|entry| entry.expect("directory entry").file_name().to_string_lossy().into_owned())
                .filter(|name| !name.starts_with('.'))
                .collect::<Vec<_>>();
            names.sort();
            names
                .into_iter()
                .map(|name| {
                    let text = std::fs::read_to_string(root.join(kind).join(&name)).expect("library file");
                    (name, text)
                })
                .collect::<Vec<_>>()
        };
        let texts = |kind: &str| files(kind).into_iter().map(|(_, text)| text).collect::<Vec<_>>();
        let sounds = files("sounds")
            .into_iter()
            .map(|(file_name, text)| serde_json::json!({"file_name": file_name, "text": text}))
            .collect::<Vec<_>>();
        serde_json::json!({"temperaments": texts("temperaments"), "bodies": texts("bodies"), "sounds": sounds}).to_string()
    }

    /// The browser apps hand an imported MeloPresto Sound to the engine with
    /// `set_live_melo_sound_json`; a sound naming a temperament or a body the
    /// library lacks is refused there with the Kernel's code, and so is a
    /// library whose sound does.
    #[test]
    fn an_imported_sound_naming_a_temperament_or_body_the_library_lacks_is_refused() {
        let library: serde_json::Value = serde_json::from_str(&library_json()).unwrap();
        let sounds = library["sounds"].as_array().unwrap();
        let index = sounds.iter().position(|s| s["file_name"] == "harpsichord.melosound").unwrap();
        let harpsichord: serde_json::Value = serde_json::from_str(sounds[index]["text"].as_str().unwrap()).unwrap();
        let mut engine = WasmModalEngine::new(&library_json()).expect("the shipped library");
        let cases = [
            ("tuning", "temperament", "no-such-temperament", "sound.temperament.unknown", "tuning.temperament"),
            ("body", "model", "NO SUCH BODY", "sound.body.unknown", "body.model"),
        ];
        for (group, key, name, code, path) in cases {
            let mut sound = harpsichord.clone();
            sound[group][key] = serde_json::Value::from(name);
            let refused = engine.set_live_melo_sound_json(&sound.to_string()).unwrap_err();
            let api = refused.api_error().expect("a melo-api refusal");
            assert_eq!(api.code_text(), code);
            let fields: serde_json::Value = serde_json::from_str(&api.fields_json()).unwrap();
            assert_eq!(fields, serde_json::json!({"path": path, "name": name}));

            let mut broken = library.clone();
            broken["sounds"][index]["text"] = serde_json::Value::from(sound.to_string());
            let refused = WasmModalEngine::new(&broken.to_string()).err().expect("the library is refused");
            let api = refused.api_error().expect("a melo-api refusal");
            assert_eq!(api.code_text(), code);
            let fields: serde_json::Value = serde_json::from_str(&api.fields_json()).unwrap();
            assert_eq!(fields, serde_json::json!({"path": format!("sounds[{index}].{path}"), "name": name}));
        }
    }

    /// The instrument panel page reads a new staff's Reference Pitch frequency
    /// through these four bindings; each hands `melo-api`'s reply or refusal on
    /// unchanged.
    #[test]
    fn the_staff_bindings_pass_melo_api_through_and_state_a_new_staffs_reference_pitch() {
        let configuration = melo_staff_default_configuration_v3_json().expect("configuration");
        assert_eq!(configuration, melo_api::melo_staff_default_configuration_v3_json().unwrap());
        let reference = melo_staff_default_reference_timeline_v1_json().expect("reference");
        assert_eq!(reference, melo_api::melo_staff_default_reference_timeline_v1_json().unwrap());
        let start = r#"{"numerator":0,"denominator":1}"#;
        let configurations = format!(r#"[{{"at":{start},"configuration":{configuration}}}]"#);
        let request = melo_staff_request_v3_json(&configurations, &reference, start).expect("request");
        assert_eq!(request, melo_api::melo_staff_request_v3_json(&configurations, &reference, start).unwrap());
        let metrics_text = melo_staff_state_v1_staff_metrics_json(&request).expect("metrics");
        assert_eq!(metrics_text, melo_api::melo_staff_state_v1_staff_metrics_json(&request).unwrap());
        let metrics: serde_json::Value = serde_json::from_str(&metrics_text).unwrap();
        let hz = metrics["reference_frequency_hz"].as_f64().expect("a frequency");
        assert!((hz - 293.66477).abs() < 1e-5, "{hz}");

        let refused = melo_staff_state_v1_staff_metrics_json("not json").unwrap_err();
        assert_eq!(refused.api_error(), melo_api::melo_staff_state_v1_staff_metrics_json("not json").err().as_ref());
        let refused = melo_staff_request_v3_json("[]", "not json", start).unwrap_err();
        assert_eq!(refused.api_error(), melo_api::melo_staff_request_v3_json("[]", "not json", start).err().as_ref());
    }

    #[test]
    fn library_text_that_cannot_be_read_is_refused() {
        let code = |text: &str| WasmModalEngine::new(text).err().expect("refused").api_error().expect("a melo-api refusal").code_text();
        assert_eq!(code("not json"), "sound.library_text.unreadable");
        assert_eq!(code("{}"), "sound.library_text.member_invalid");
        assert_eq!(code(r#"{"temperaments":[],"bodies":[],"sounds":[{"file_name":"x.melosound"}]}"#), "sound.library_text.member_invalid");
        assert_eq!(code(r#"{"temperaments":[1],"bodies":[],"sounds":[]}"#), "sound.library_text.member_invalid");
        assert!(melo_sound_catalog_entries_json("{}").is_err());
        assert!(melo_sound_preset_json(&library_json(), "no such sound").is_err());
        let mut broken: serde_json::Value = serde_json::from_str(&library_json()).unwrap();
        broken["temperaments"][0] = serde_json::json!("{}");
        assert!(WasmModalEngine::new(&broken.to_string()).is_err());
    }

    #[test]
    fn canonical_pack_matches_the_35_name_vocabulary() {
        let expected = [
            (-17, "Fu"),
            (-16, "Du"),
            (-15, "Su"),
            (-14, "Ru"),
            (-13, "Lu"),
            (-12, "Mu"),
            (-11, "Tu"),
            (-10, "Fe"),
            (-9, "De"),
            (-8, "Se"),
            (-7, "Ra"),
            (-6, "Le"),
            (-5, "Me"),
            (-4, "Te"),
            (-3, "Fa"),
            (-2, "Do"),
            (-1, "So"),
            (0, "Re"),
            (1, "La"),
            (2, "Mi"),
            (3, "Ti"),
            (4, "Fi"),
            (5, "Di"),
            (6, "Si"),
            (7, "Ri"),
            (8, "Li"),
            (9, "My"),
            (10, "Ty"),
            (11, "Fy"),
            (12, "Dy"),
            (13, "Sy"),
            (14, "Ry"),
            (15, "Ly"),
            (16, "Mw"),
            (17, "Tw"),
        ];
        for (nGen, label) in expected {
            assert_eq!(
                note_class_display_label(nGen, "melo-canonical-solfa").unwrap(),
                label,
                "nGen={nGen}"
            );
        }
    }

    #[test]
    fn movable_origin_is_re_across_packs() {
        // nGen = 0 is the lattice origin -> index 3 of each naturals row.
        assert_eq!(
            note_class_display_label(0, "melo-canonical-solfa").unwrap(),
            "Re"
        );
        assert_eq!(note_class_display_label(0, "western-letter").unwrap(), "D");
        assert_eq!(note_class_display_label(0, "sargam-current").unwrap(), "Re");
        assert_eq!(
            note_class_display_label(0, "french-solfege-current").unwrap(),
            "Re"
        );
    }

    #[test]
    fn scope_and_pack_errors() {
        assert!(note_class_display_label(18, "melo-canonical-solfa").is_err());
        assert!(note_class_display_label(-18, "melo-canonical-solfa").is_err());
        assert!(note_class_display_label(0, "NOPE").is_err());
    }

    #[test]
    fn diatonic_flags_naturals_only() {
        for nGen in -3..=3 {
            assert!(is_diatonic(nGen), "nGen={nGen} should be diatonic");
        }
        assert!(!is_diatonic(4));
        assert!(!is_diatonic(-4));
        assert!(!is_diatonic(99));
    }

    #[test]
    fn octave_number_is_p8_plus_offset() {
        for nGen in -17..=17 {
            for nPer in -3..=3 {
                assert_eq!(octave_number(nPer, nGen), Ok(nPer + octave_offset(nGen)));
            }
        }
    }

    #[test]
    fn octave_number_survives_extreme_coordinates() {
        // Browser callers can pass any i32; extreme coordinates must surface
        // as an error, never a wrap or panic (adversarial review 2026-08-25,
        // octave-overflow family).
        assert!(octave_number(0, i32::MAX).is_err());
        assert!(octave_number(i32::MIN, -2).is_err());
    }

    #[test]
    fn note_label_pack_ids_include_the_current_four() {
        let ids = note_label_pack_ids();
        for id in [
            "melo-canonical-solfa",
            "western-letter",
            "sargam-current",
            "french-solfege-current",
        ] {
            assert!(ids.contains(&id.to_string()), "{id}");
        }
    }

    #[test]
    fn bundled_catalog_exports_full_melo_sound_dtos() {
        let entries = melo_sound_catalog_entries_json(&library_json()).expect("catalog entries JSON");
        let sounds = melo_sound_catalog_sounds_json(&library_json()).expect("catalog sounds JSON");
        assert!(entries.contains("Call me Mellow Cello"));
        assert!(sounds.contains("CC-BY-4.0"));

        let preset = melo_sound_preset_json(&library_json(), "Harpsichord").expect("Harpsichord DTO JSON");
        let exported = melo_sound_export_json_from_dto_json(&preset)
            .expect("canonical exported MeloPresto Sound JSON");
        assert!(exported.contains("\"name\": \"Harpsichord\""));
        assert_eq!(
            melo_sound_validate_json(&exported).expect("validation diagnostics"),
            "[]"
        );
    }

    #[test]
    fn layout_exports_route_through_api_json() {
        assert_eq!(
            wicki_layout_lattice_point_json(2, 5).expect("layout position json"),
            r#"{"nPer":0,"nGen":0}"#
        );

        let defaults = serde_json::from_str::<serde_json::Value>(&universal_defaults_json())
            .expect("universal defaults value");
        let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
        assert_eq!(finger_width_mm, 18.0);
        let pane_json =
            whobawi_pane_layout_json(800.0, 360.0, 160.0 / 25.4, finger_width_mm, false, 0, 0)
                .expect("pane layout json");
        let pane = serde_json::from_str::<serde_json::Value>(&pane_json).expect("pane value");
        let center = |n_per: i64, n_gen: i64| -> (f64, f64) {
            let cell = pane["cells"]
                .as_array()
                .expect("cells")
                .iter()
                .find(|cell| {
                    cell["lattice_point"]["nPer"] == n_per && cell["lattice_point"]["nGen"] == n_gen
                })
                .expect("cell");
            (
                cell["center"]["x"].as_f64().unwrap(),
                cell["center"]["y"].as_f64().unwrap(),
            )
        };
        let hit_count = |x: f64, y: f64| -> usize {
            serde_json::from_str::<serde_json::Value>(
                &whobawi_touch_hits_json(&pane_json, x, y).expect("hits json"),
            )
            .expect("hits value")
            .as_array()
            .expect("hits")
            .len()
        };
        let re0 = center(0, 0);
        let m5 = center(0, 1);
        assert_eq!(hit_count(re0.0, re0.1), 1);
        assert_eq!(hit_count((re0.0 + m5.0) / 2.0, (re0.1 + m5.1) / 2.0), 2);
    }

    #[test]
    fn wasm_modal_engine_renders_non_silent_samples() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        assert_eq!(dtf0_note_for_period_generator(-1, 0), Some(50));
        assert_eq!(dtf0_note_for_period_generator(0, 12), Some(1042));
        let asked = engine.note_frequency(-1, 0).expect("note frequency");
        assert_eq!(engine.active_voice_count(), 0);
        let out = engine.note_on_2032(50, 0.9).expect("note on");
        assert!(out.contains("f0_hz"));
        let reply: serde_json::Value = serde_json::from_str(&out).expect("reply JSON");
        assert_eq!(reply["f0_hz"].as_f64(), Some(asked));
        assert!(engine.active_voice_count() > 0);

        let samples = engine.render_interleaved(512);
        assert_eq!(samples.len(), 1024);
        assert!(samples.iter().any(|sample| sample.abs() > 0.000_001));

        engine.note_off_2032(50).expect("note off");
    }

    #[test]
    fn wasm_modal_engine_render_stereo_into_fills_output_slices() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.note_on_2032(50, 0.9).expect("note on");

        let mut left = vec![0.0; 512];
        let mut right = vec![0.0; 512];
        engine.render_stereo_into(&mut left, &mut right);

        assert!(left.iter().any(|sample| sample.abs() > 0.000_001));
        assert!(right.iter().any(|sample| sample.abs() > 0.000_001));
        engine.note_off_2032(50).expect("note off");
    }

    #[test]
    fn wasm_modal_engine_render_stereo_into_matches_interleaved_render() {
        let mut stereo = WasmModalEngine::new(&library_json()).expect("stereo engine");
        let mut interleaved = WasmModalEngine::new(&library_json()).expect("interleaved engine");
        for engine in [&mut stereo, &mut interleaved] {
            engine
                .set_instrument("Harpsichord")
                .expect("known instrument");
            engine.note_on_2032(50, 0.9).expect("note on");
        }

        let mut left = vec![0.0; 512];
        let mut right = vec![0.0; 512];
        stereo.render_stereo_into(&mut left, &mut right);
        let samples = interleaved.render_interleaved(512);

        for (frame, (left_sample, right_sample)) in left.iter().zip(right.iter()).enumerate() {
            assert!(
                (*left_sample - samples[frame * 2]).abs() < 0.000_001,
                "left frame {frame} differs"
            );
            assert!(
                (*right_sample - samples[frame * 2 + 1]).abs() < 0.000_001,
                "right frame {frame} differs"
            );
        }
    }

    #[test]
    fn an_app_chosen_gain_keeps_a_sustained_continuous_preset_below_clip() {
        // The binding sets no gain of its own: an app chooses one. A browser
        // app that sets a tenth of full scale keeps this sustained preset
        // below the renderer's hard clip.
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine.set_master(0.10).expect("gain in range");
        engine.set_instrument("Zen").expect("known instrument");
        engine.note_on_2032(50, 0.9).expect("note on");

        let samples = engine.render_interleaved(48_000);
        assert!(samples.iter().any(|sample| sample.abs() > 0.000_001));
        let max_abs = samples
            .iter()
            .fold(0.0_f32, |max, sample| max.max(sample.abs()));
        let clipped = samples
            .iter()
            .filter(|sample| sample.abs() >= 0.999)
            .count();
        assert!(
            samples.iter().all(|sample| sample.abs() < 0.999),
            "a tenth of full scale should keep factory continuous presets below hard clip \
             (max_abs={max_abs}, clipped_samples={clipped})"
        );

        engine.note_off_2032(50).expect("note off");
    }

    #[test]
    fn wasm_modal_engine_exposes_live_param_schema_and_typed_setters() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let schema = engine.param_schema_json().expect("schema");
        assert!(schema.contains("\"resonator.brightness\""));
        assert!(schema.contains("\"set_brightness\""));
        assert!(schema.contains("\"expression_axis.arousal\""));
        assert!(schema.contains("\"set_arousal\""));
        assert!(schema.contains("\"tuning.prime_limit\""));
        assert!(schema.contains("\"set_prime_limit\""));

        engine.set_brightness(111.0).expect("typed brightness");
        assert_eq!(engine.brightness().expect("brightness"), 111.0);
        engine
            .set_param_f32("resonator.brightness", 112.0)
            .expect("generic brightness");
        assert_eq!(
            engine
                .get_param_f32("resonator.brightness")
                .expect("generic getter"),
            112.0
        );
        engine.set_arousal(0.5).expect("typed arousal");
        assert_eq!(engine.arousal().expect("arousal"), 0.5);
        engine
            .set_param_f32("expression_axis.arousal", -0.5)
            .expect("generic arousal");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal")
                .expect("generic arousal getter"),
            -0.5
        );
        engine.set_prime_limit(0.0).expect("typed prime limit");
        assert_eq!(engine.prime_limit().expect("prime limit"), 0.0);
        engine
            .set_param_f32("tuning.prime_limit", 2.0)
            .expect("generic prime limit");
        assert_eq!(
            engine
                .get_param_f32("tuning.prime_limit")
                .expect("generic prime limit getter"),
            2.0
        );
        assert!(engine.set_param_f32("tuning.prime_limit", 1.5).is_err());
    }

    #[test]
    fn wasm_blue_axis_round_trips_through_the_generic_param_chain() {
        // Mirrors the arousal round-trip: the Blue Axis needs zero new WASM
        // surface — one registry id through the generic f32 passthrough.
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        assert_eq!(
            engine.get_param_f32("blue.axis").expect("default"),
            0.0,
            "the axis rests at the tempered center"
        );
        engine
            .set_param_f32("blue.axis", -0.474)
            .expect("generic blue axis");
        assert_eq!(
            engine
                .get_param_f32("blue.axis")
                .expect("generic blue axis getter"),
            -0.474
        );
        assert!(
            engine.set_param_f32("blue.axis", 2.0).is_err(),
            "a Blue Axis position outside its range is refused"
        );
        assert_eq!(
            engine.get_param_f32("blue.axis").expect("unchanged"),
            -0.474
        );
        assert!(engine.set_param_f32("blue.axis", f32::NAN).is_err());
        let schema = engine.param_schema_json().expect("schema");
        assert!(schema.contains("\"blue.axis\""));
        assert!(schema.contains("\"set_blue_axis\""));
    }

    #[test]
    fn wasm_arousal_typed_and_generic_setters_agree() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_arousal(0.5).expect("typed arousal");
        assert_eq!(engine.arousal().expect("arousal"), 0.5);
        engine
            .set_param_f32("expression_axis.arousal", -0.5)
            .expect("generic arousal");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal")
                .expect("generic arousal getter"),
            -0.5
        );
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.retained_energy")
                .expect("retained energy getter"),
            -0.65
        );
        engine
            .set_param_f32("expression_axis.arousal.retained_energy", -0.25)
            .expect("generic retained energy");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.retained_energy")
                .expect("retained energy getter"),
            -0.25
        );
    }

    #[test]
    fn wasm_reverb_mix_edit_changes_rendered_sound() {
        let mut dry = WasmModalEngine::new(&library_json()).expect("embedded dry engine");
        let mut wet = WasmModalEngine::new(&library_json()).expect("embedded wet engine");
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

        let dry_samples = dry.render_interleaved(48_000);
        let wet_samples = wet.render_interleaved(48_000);
        let diff = dry_samples
            .iter()
            .zip(wet_samples.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = dry_samples.iter().map(|sample| sample.abs()).sum::<f32>();

        assert!(
            signal > 0.0 && diff / signal > 0.10,
            "WASM reverb mix dry/wet render should materially differ, diff {diff}, signal {signal}"
        );
    }

    #[test]
    fn wasm_live_edit_keeps_active_voice_allocated() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        engine.note_on_2032(50, 0.9).expect("note on");
        let before = engine.active_voice_count();

        engine.set_brightness(200.0).expect("live brightness");

        assert_eq!(engine.active_voice_count(), before);
        engine.note_off_2032(50).expect("note off");
    }

    #[test]
    fn wasm_uses_kernel_maps_for_tone_diamond_y_dtf0() {
        let mut engine = WasmModalEngine::new(&library_json()).expect("embedded engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        let regular: serde_json::Value =
            serde_json::from_str(&engine.note_on_2032(69, 0.9).expect("regular note"))
                .expect("regular DTf0 output");
        engine.all_off();

        engine.set_tone_diamond(50.0, 100.0).expect("JI DTf0 path");
        let ji: serde_json::Value =
            serde_json::from_str(&engine.note_on_2032(69, 0.9).expect("JI note"))
                .expect("JI DTf0 output");

        assert!(regular["ji_cents"].is_null());
        assert!(ji["ji_cents"].is_number());
        let regular_f0 = regular["f0_hz"].as_f64().expect("regular f0");
        let ji_f0 = ji["f0_hz"].as_f64().expect("JI f0");
        assert!(
            (regular_f0 - ji_f0).abs() > 0.01,
            "Tone Diamond Y should change DTf0 pitch through kernel-owned JI maps"
        );
    }

    #[test]
    fn wasm_tone_diamond_x_edit_changes_held_major_seventh_render() {
        let mut base = WasmModalEngine::new(&library_json()).expect("embedded base engine");
        let mut edited = WasmModalEngine::new(&library_json()).expect("embedded edited engine");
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
            for note in [62, 69, 90, 97] {
                engine.note_on_2032(note, 0.8).expect("DTf0 chord note on");
            }
        }

        let _ = base.render_interleaved(2048);
        let _ = edited.render_interleaved(2048);
        edited
            .set_tone_diamond_x(100.0)
            .expect("tempered Tone Diamond X");

        let base_samples = base.render_interleaved(4096);
        let edited_samples = edited.render_interleaved(4096);
        let diff = base_samples
            .iter()
            .zip(edited_samples.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        let signal = base_samples.iter().map(|sample| sample.abs()).sum::<f32>();

        assert!(
            signal > 0.0 && diff / signal > 0.01,
            "WASM held major-7th render should change after Tone Diamond X edit, diff {diff}, signal {signal}"
        );
    }
}
