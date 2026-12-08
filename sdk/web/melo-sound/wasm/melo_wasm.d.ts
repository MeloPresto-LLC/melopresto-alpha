declare namespace wasm_bindgen {
    /* tslint:disable */
    /* eslint-disable */

    export class WasmModalEngine {
        free(): void;
        [Symbol.dispose](): void;
        active_voice_count(): number;
        all_off(): void;
        arousal(): number;
        body_model(): string;
        body_xfade(): number;
        bow_attack_ms(): number;
        bow_decay_ms(): number;
        bow_release_ms(): number;
        bow_sustain(): number;
        brightness(): number;
        continuous_fade(): number;
        continuous_pitch(): number;
        continuous_q(): number;
        current_instrument(): string;
        decay(): number;
        exciter_mode(): string;
        get_param_f32(id: string): number;
        impact_hardness(): number;
        instruments_json(): string;
        material(): number;
        mic_gain(): number;
        /**
         * Builds a sound engine from the sound library the application hands over.
         *
         * `library_json` is one JSON text:
         * `{"temperaments": [text, ...], "bodies": [text, ...], "sounds": [{"file_name": name, "text": text}, ...]}`.
         * Each `text` is the whole text of one library file, unchanged: a
         * temperament file, a body file, or a MeloPresto Sound file with its file
         * name. The engine holds no library of its own. The SDK's copy of the
         * MeloPresto library in this form is the generated script
         * `sdk/web/melo-sound/melo_sound_library_text.js`, which sets
         * `globalThis.MELO_SOUND_LIBRARY_JSON`.
         */
        constructor(library_json: string);
        noise_attack_ms(): number;
        noise_decay_ms(): number;
        noise_release_ms(): number;
        noise_sustain(): number;
        /**
         * `melo_api::ModalEngine::note_frequency`.
         */
        note_frequency(nPer: number, nGen: number): number;
        note_off_2032(note: number): string;
        note_off_decay(): number;
        note_on_2032(note: number, velocity: number): string;
        output_volume(): number;
        param_schema_json(): string;
        pluck_position(): number;
        pluck_size(): number;
        /**
         * Prepare through the same exact snapshot adapter as the native instrument.
         */
        prepare_realtime_snapshot_json(json: string): string;
        prime_limit(): number;
        render_interleaved(frames: number): Float32Array;
        render_stereo_into(left: Float32Array, right: Float32Array): void;
        reverb_damping(): number;
        reverb_mix(): number;
        reverb_room_size(): number;
        set_arousal(value: number): void;
        set_body_model(value: string): void;
        set_body_xfade(value: number): void;
        set_bow_attack_ms(value: number): void;
        set_bow_decay_ms(value: number): void;
        set_bow_release_ms(value: number): void;
        set_bow_sustain(value: number): void;
        set_brightness(value: number): void;
        set_continuous_fade(value: number): void;
        set_continuous_pitch(value: number): void;
        set_continuous_q(value: number): void;
        set_decay(value: number): void;
        set_exciter_mode(value: string): void;
        set_impact_hardness(value: number): void;
        set_instrument(name: string): void;
        set_live_melo_sound_json(json: string): void;
        set_master(gain: number): void;
        set_material(value: number): void;
        set_mic_gain(value: number): void;
        set_noise_attack_ms(value: number): void;
        set_noise_decay_ms(value: number): void;
        set_noise_release_ms(value: number): void;
        set_noise_sustain(value: number): void;
        set_note_off_decay(value: number): void;
        set_output_volume(value: number): void;
        set_param_f32(id: string, value: number): void;
        set_pluck_position(value: number): void;
        set_pluck_size(value: number): void;
        set_prime_limit(value: number): void;
        set_reverb_damping(value: number): void;
        set_reverb_mix(value: number): void;
        set_reverb_room_size(value: number): void;
        set_sample_rate(sample_rate: number): void;
        set_tone_diamond(x: number, y: number): void;
        set_tone_diamond_x(value: number): void;
        set_tone_diamond_y(value: number): void;
        set_tuning_generator_cents(value: number): void;
        set_tuning_period_cents(value: number): void;
        set_tuning_reference_tone(value: number): void;
        set_tuning_snapshot(temperament: string, generator_cents: number, period_cents: number, reference_tone: number, prime_limit: number, tone_diamond_x: number, tone_diamond_y: number): void;
        set_vibrato_amount(value: number): void;
        set_vibrato_attack(value: number): void;
        set_vibrato_speed(value: number): void;
        tone_diamond_x(): number;
        tone_diamond_y(): number;
        tuning_generator_cents(): number;
        tuning_period_cents(): number;
        tuning_reference_tone(): number;
        vibrato_amount(): number;
        vibrato_attack(): number;
        vibrato_speed(): number;
    }

    export class WasmRealtimePlatformSession {
        free(): void;
        [Symbol.dispose](): void;
        connect(route: string, mode: string): void;
        disconnect(): void;
        end_voice(voice_id: bigint): void;
        constructor(max_voices: number, queue_capacity: number);
        reset_json(): string;
        start_voice(voice_id: bigint, note_on_packets_json: string, note_off_packets_json: string): void;
        take_next_json(): string | undefined;
    }

    /**
     * The 2032 note number at lattice position `(nPer, nGen)`, or `undefined`
     * when the 2032 note table holds no note there.
     */
    export function dtf0_note_for_period_generator(nPer: number, nGen: number): number | undefined;

    /**
     * Whether the note class at `nGen` is diatonic (a natural; nGen in [-3, +3]).
     */
    export function is_diatonic(nGen: number): boolean;

    /**
     * MeloPresto Sound catalog entries of the given library text, as JSON. The
     * library text has the form [`WasmModalEngine::new`] takes.
     */
    export function melo_sound_catalog_entries_json(library_json: string): string;

    /**
     * Full MeloPresto Sound DTOs of the given library text, as JSON.
     */
    export function melo_sound_catalog_sounds_json(library_json: string): string;

    /**
     * Parse DTO JSON and export normalized canonical MeloPresto Sound JSON through `melo-api`.
     */
    export function melo_sound_export_json_from_dto_json(dto_json: string): string;

    /**
     * Parse canonical MeloPresto Sound JSON through `melo-api` and return DTO JSON.
     */
    export function melo_sound_import_json_to_dto_json(contents: string): string;

    /**
     * One full MeloPresto Sound DTO of the given library text, as JSON.
     */
    export function melo_sound_preset_json(library_json: string, name: string): string;

    /**
     * Validate canonical MeloPresto Sound JSON through `melo-api`, returning diagnostic JSON.
     */
    export function melo_sound_validate_json(contents: string): string;

    /**
     * The configuration of a newly authored staff, as JSON
     * (`melo_api::melo_staff_default_configuration_v3_json`).
     */
    export function melo_staff_default_configuration_v3_json(): string;

    /**
     * The initial reference of a newly authored composition, as JSON
     * (`melo_api::melo_staff_default_reference_timeline_v1_json`).
     */
    export function melo_staff_default_reference_timeline_v1_json(): string;

    /**
     * A staff request assembled from configurations, a reference timeline and a
     * score time, each as JSON (`melo_api::melo_staff_request_v3_json`).
     */
    export function melo_staff_request_v3_json(configurations_json: string, timeline_json: string, at_json: string): string;

    /**
     * A staff state's generator and period widths in cents and its Reference
     * Pitch frequency in hertz, as JSON (`melo_api::melo_staff_state_v1_staff_metrics_json`).
     */
    export function melo_staff_state_v1_staff_metrics_json(state_json: string): string;

    /**
     * The pack-dependent display label for the note class at coordinate `nGen`.
     * Errors (throws in JS) if `nGen` is outside the MeloPresto scope [-17, +17] or the
     * pack id is unknown.
     */
    export function note_class_display_label(nGen: number, pack_id: string): string;

    /**
     * The note of note class `n_gen` in octave `octave`, as JSON
     * `{"nPer": .., "nGen": ..}` (`melo_api::note_for_class_octave_json`). Errors
     * (throws in JS) on an out-of-scope `n_gen` or an octave whose note leaves
     * `i32` range.
     */
    export function note_for_class_octave_json(n_gen: number, octave: number): string;

    /**
     * The bundled note-label pack ids, in display order.
     */
    export function note_label_pack_ids(): string[];

    /**
     * The display label of the note at lattice point `(nPer, nGen)`: the pack's
     * class label followed by the octave number as a subscript with a subscript
     * minus sign (`Re₀`, `Fa₋₂`). Errors (throws in JS) on an out-of-scope `nGen`,
     * an octave outside `i32` range, or an unknown pack id.
     */
    export function note_name_display_label(nPer: number, nGen: number, pack_id: string): string;

    /**
     * The octave number of the lattice point `(nPer, nGen)`. Errors on an
     * out-of-scope `nGen` or coordinates whose octave leaves `i32` range.
     */
    export function octave_number(nPer: number, nGen: number): number;

    /**
     * The octave offset contributed by the `nGen` coordinate alone.
     */
    export function octave_offset(nGen: number): number;

    /**
     * Canonical song reader shared with native applications.
     */
    export function song_validate_json(input: string): string;

    /**
     * Every universal default as one JSON object (`melo_api::universal_defaults_json`).
     */
    export function universal_defaults_json(): string;

    /**
     * The jammer button-field for a pane: canonical button outlines at the
     * Kernel's spacing for the given fingertip width (`melo_api::whobawi_pane_layout_json`).
     */
    export function whobawi_pane_layout_json(width: number, height: number, px_per_mm: number, finger_width_mm: number, mirrored: boolean, anchor_n_gen: number, anchor_octave: number): string;

    /**
     * The view anchors at which `whobawi_pane_layout_json` shows every note of
     * `notes_json` on the pane (`melo_api::whobawi_pane_view_anchors_for_notes_json`).
     */
    export function whobawi_pane_view_anchors_for_notes_json(width: number, height: number, px_per_mm: number, finger_width_mm: number, mirrored: boolean, notes_json: string): string;

    /**
     * The notes a fingertip sounds when the centre of its touch is at `(x, y)`
     * on a layout from `whobawi_pane_layout_json` (`melo_api::whobawi_touch_hits_json`).
     */
    export function whobawi_touch_hits_json(layout_json: string, x: number, y: number): string;

    /**
     * The lattice point at a row and column of the note layout, as JSON
     * `{"nPer": .., "nGen": ..}` (`melo_api::wicki_layout_lattice_point`).
     */
    export function wicki_layout_lattice_point_json(row: number, column: number): string;

}
declare type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

declare interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmmodalengine_free: (a: number, b: number) => void;
    readonly __wbg_wasmrealtimeplatformsession_free: (a: number, b: number) => void;
    readonly dtf0_note_for_period_generator: (a: number, b: number) => number;
    readonly is_diatonic: (a: number) => number;
    readonly melo_sound_catalog_entries_json: (a: number, b: number) => [number, number, number, number];
    readonly melo_sound_catalog_sounds_json: (a: number, b: number) => [number, number, number, number];
    readonly melo_sound_export_json_from_dto_json: (a: number, b: number) => [number, number, number, number];
    readonly melo_sound_import_json_to_dto_json: (a: number, b: number) => [number, number, number, number];
    readonly melo_sound_preset_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly melo_sound_validate_json: (a: number, b: number) => [number, number, number, number];
    readonly melo_staff_default_configuration_v3_json: () => [number, number, number, number];
    readonly melo_staff_default_reference_timeline_v1_json: () => [number, number, number, number];
    readonly melo_staff_request_v3_json: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly melo_staff_state_v1_staff_metrics_json: (a: number, b: number) => [number, number, number, number];
    readonly note_class_display_label: (a: number, b: number, c: number) => [number, number, number, number];
    readonly note_for_class_octave_json: (a: number, b: number) => [number, number, number, number];
    readonly note_label_pack_ids: () => [number, number];
    readonly note_name_display_label: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly octave_number: (a: number, b: number) => [number, number, number];
    readonly song_validate_json: (a: number, b: number) => [number, number, number, number];
    readonly universal_defaults_json: () => [number, number];
    readonly wasmmodalengine_active_voice_count: (a: number) => number;
    readonly wasmmodalengine_all_off: (a: number) => void;
    readonly wasmmodalengine_arousal: (a: number) => [number, number, number];
    readonly wasmmodalengine_body_model: (a: number) => [number, number, number, number];
    readonly wasmmodalengine_body_xfade: (a: number) => [number, number, number];
    readonly wasmmodalengine_bow_attack_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_bow_decay_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_bow_release_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_bow_sustain: (a: number) => [number, number, number];
    readonly wasmmodalengine_brightness: (a: number) => [number, number, number];
    readonly wasmmodalengine_continuous_fade: (a: number) => [number, number, number];
    readonly wasmmodalengine_continuous_pitch: (a: number) => [number, number, number];
    readonly wasmmodalengine_continuous_q: (a: number) => [number, number, number];
    readonly wasmmodalengine_current_instrument: (a: number) => [number, number];
    readonly wasmmodalengine_decay: (a: number) => [number, number, number];
    readonly wasmmodalengine_exciter_mode: (a: number) => [number, number, number, number];
    readonly wasmmodalengine_get_param_f32: (a: number, b: number, c: number) => [number, number, number];
    readonly wasmmodalengine_impact_hardness: (a: number) => [number, number, number];
    readonly wasmmodalengine_instruments_json: (a: number) => [number, number, number, number];
    readonly wasmmodalengine_material: (a: number) => [number, number, number];
    readonly wasmmodalengine_mic_gain: (a: number) => [number, number, number];
    readonly wasmmodalengine_new: (a: number, b: number) => [number, number, number];
    readonly wasmmodalengine_noise_attack_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_noise_decay_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_noise_release_ms: (a: number) => [number, number, number];
    readonly wasmmodalengine_noise_sustain: (a: number) => [number, number, number];
    readonly wasmmodalengine_note_frequency: (a: number, b: number, c: number) => [number, number, number];
    readonly wasmmodalengine_note_off_2032: (a: number, b: number) => [number, number, number, number];
    readonly wasmmodalengine_note_off_decay: (a: number) => [number, number, number];
    readonly wasmmodalengine_note_on_2032: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmmodalengine_output_volume: (a: number) => [number, number, number];
    readonly wasmmodalengine_param_schema_json: (a: number) => [number, number, number, number];
    readonly wasmmodalengine_pluck_position: (a: number) => [number, number, number];
    readonly wasmmodalengine_pluck_size: (a: number) => [number, number, number];
    readonly wasmmodalengine_prepare_realtime_snapshot_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasmmodalengine_prime_limit: (a: number) => [number, number, number];
    readonly wasmmodalengine_render_interleaved: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_render_stereo_into: (a: number, b: number, c: number, d: any, e: number, f: number, g: any) => void;
    readonly wasmmodalengine_reverb_damping: (a: number) => [number, number, number];
    readonly wasmmodalengine_reverb_mix: (a: number) => [number, number, number];
    readonly wasmmodalengine_reverb_room_size: (a: number) => [number, number, number];
    readonly wasmmodalengine_set_arousal: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_body_model: (a: number, b: number, c: number) => [number, number];
    readonly wasmmodalengine_set_body_xfade: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_bow_attack_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_bow_decay_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_bow_release_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_bow_sustain: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_brightness: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_continuous_fade: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_continuous_pitch: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_continuous_q: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_decay: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_exciter_mode: (a: number, b: number, c: number) => [number, number];
    readonly wasmmodalengine_set_impact_hardness: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_instrument: (a: number, b: number, c: number) => [number, number];
    readonly wasmmodalengine_set_live_melo_sound_json: (a: number, b: number, c: number) => [number, number];
    readonly wasmmodalengine_set_master: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_material: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_mic_gain: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_noise_attack_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_noise_decay_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_noise_release_ms: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_noise_sustain: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_note_off_decay: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_output_volume: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_param_f32: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmmodalengine_set_pluck_position: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_pluck_size: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_prime_limit: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_reverb_damping: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_reverb_mix: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_reverb_room_size: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_sample_rate: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tone_diamond: (a: number, b: number, c: number) => [number, number];
    readonly wasmmodalengine_set_tone_diamond_x: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tone_diamond_y: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tuning_generator_cents: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tuning_period_cents: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tuning_reference_tone: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_tuning_snapshot: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number];
    readonly wasmmodalengine_set_vibrato_amount: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_vibrato_attack: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_set_vibrato_speed: (a: number, b: number) => [number, number];
    readonly wasmmodalengine_tone_diamond_x: (a: number) => [number, number, number];
    readonly wasmmodalengine_tone_diamond_y: (a: number) => [number, number, number];
    readonly wasmmodalengine_tuning_generator_cents: (a: number) => [number, number, number];
    readonly wasmmodalengine_tuning_period_cents: (a: number) => [number, number, number];
    readonly wasmmodalengine_tuning_reference_tone: (a: number) => [number, number, number];
    readonly wasmmodalengine_vibrato_amount: (a: number) => [number, number, number];
    readonly wasmmodalengine_vibrato_attack: (a: number) => [number, number, number];
    readonly wasmmodalengine_vibrato_speed: (a: number) => [number, number, number];
    readonly wasmrealtimeplatformsession_connect: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmrealtimeplatformsession_disconnect: (a: number) => void;
    readonly wasmrealtimeplatformsession_end_voice: (a: number, b: bigint) => [number, number];
    readonly wasmrealtimeplatformsession_new: (a: number, b: number) => [number, number, number];
    readonly wasmrealtimeplatformsession_reset_json: (a: number) => [number, number, number, number];
    readonly wasmrealtimeplatformsession_start_voice: (a: number, b: bigint, c: number, d: number, e: number, f: number) => [number, number];
    readonly wasmrealtimeplatformsession_take_next_json: (a: number) => [number, number, number, number];
    readonly whobawi_pane_layout_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly whobawi_pane_view_anchors_for_notes_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly whobawi_touch_hits_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wicki_layout_lattice_point_json: (a: number, b: number) => [number, number, number, number];
    readonly octave_offset: (a: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
declare function wasm_bindgen (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
