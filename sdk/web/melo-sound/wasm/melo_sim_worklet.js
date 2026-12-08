// GENERATED SDK DEMO SUPPORT FILE.
// Source: sdk/web/melo-sound/build_wasm.py and sdk/web/melo-sound/wasm/melo_wasm.js.
// Rebuild: python3 sdk/web/melo-sound/build_wasm.py
// Do not hand-edit this generated worklet; edit Rust sources or the generator.

var __meloWorkletGlobal = typeof globalThis !== "undefined" ? globalThis : self;
var TextDecoder = typeof __meloWorkletGlobal.TextDecoder === "function" ? __meloWorkletGlobal.TextDecoder : class {
    constructor(_label, _options) {}
    decode(input) {
        const bytes = input instanceof Uint8Array ? input : new Uint8Array(input || []);
        let out = "";
        for (let i = 0; i < bytes.length;) {
            const b0 = bytes[i++];
            if (b0 < 0x80) {
                out += String.fromCharCode(b0);
            } else if (b0 >= 0xC0 && b0 < 0xE0 && i < bytes.length) {
                const b1 = bytes[i++] & 0x3F;
                out += String.fromCharCode(((b0 & 0x1F) << 6) | b1);
            } else if (b0 >= 0xE0 && b0 < 0xF0 && i + 1 < bytes.length) {
                const b1 = bytes[i++] & 0x3F;
                const b2 = bytes[i++] & 0x3F;
                out += String.fromCharCode(((b0 & 0x0F) << 12) | (b1 << 6) | b2);
            } else if (b0 >= 0xF0 && b0 < 0xF8 && i + 2 < bytes.length) {
                const b1 = bytes[i++] & 0x3F;
                const b2 = bytes[i++] & 0x3F;
                const b3 = bytes[i++] & 0x3F;
                let cp = ((b0 & 0x07) << 18) | (b1 << 12) | (b2 << 6) | b3;
                cp -= 0x10000;
                out += String.fromCharCode(0xD800 + (cp >> 10), 0xDC00 + (cp & 0x3FF));
            } else {
                out += "\uFFFD";
            }
        }
        return out;
    }
};
var TextEncoder = typeof __meloWorkletGlobal.TextEncoder === "function" ? __meloWorkletGlobal.TextEncoder : class {
    encode(input) {
        const str = String(input);
        const bytes = [];
        for (let i = 0; i < str.length; i += 1) {
            let cp = str.charCodeAt(i);
            if (cp >= 0xD800 && cp <= 0xDBFF && i + 1 < str.length) {
                const next = str.charCodeAt(i + 1);
                if (next >= 0xDC00 && next <= 0xDFFF) {
                    cp = 0x10000 + ((cp - 0xD800) << 10) + (next - 0xDC00);
                    i += 1;
                }
            }
            if (cp < 0x80) {
                bytes.push(cp);
            } else if (cp < 0x800) {
                bytes.push(0xC0 | (cp >> 6), 0x80 | (cp & 0x3F));
            } else if (cp < 0x10000) {
                bytes.push(0xE0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3F), 0x80 | (cp & 0x3F));
            } else {
                bytes.push(0xF0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3F), 0x80 | ((cp >> 6) & 0x3F), 0x80 | (cp & 0x3F));
            }
        }
        return new Uint8Array(bytes);
    }
    encodeInto(input, view) {
        const encoded = this.encode(input);
        const written = Math.min(encoded.length, view.length);
        view.set(encoded.subarray(0, written));
        return { read: String(input).length, written };
    }
};
// GENERATED SDK DEMO SUPPORT FILE.
// Source: Libraries/melo/crates/melo-wasm and wasm-bindgen.
// Rebuild: python3 sdk/web/melo-sound/build_wasm.py
// Do not hand-edit this generated binding; edit Rust sources or the generator.
let wasm_bindgen = (function(exports) {
    let script_src;
    if (typeof document !== 'undefined' && document.currentScript !== null) {
        script_src = new URL(document.currentScript.src, location.href).toString();
    }

    class WasmModalEngine {
        __destroy_into_raw() {
            const ptr = this.__wbg_ptr;
            this.__wbg_ptr = 0;
            WasmModalEngineFinalization.unregister(this);
            return ptr;
        }
        free() {
            const ptr = this.__destroy_into_raw();
            wasm.__wbg_wasmmodalengine_free(ptr, 0);
        }
        /**
         * @returns {number}
         */
        active_voice_count() {
            const ret = wasm.wasmmodalengine_active_voice_count(this.__wbg_ptr);
            return ret >>> 0;
        }
        all_off() {
            wasm.wasmmodalengine_all_off(this.__wbg_ptr);
        }
        /**
         * @returns {number}
         */
        arousal() {
            const ret = wasm.wasmmodalengine_arousal(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {string}
         */
        body_model() {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_body_model(this.__wbg_ptr);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        body_xfade() {
            const ret = wasm.wasmmodalengine_body_xfade(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        bow_attack_ms() {
            const ret = wasm.wasmmodalengine_bow_attack_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        bow_decay_ms() {
            const ret = wasm.wasmmodalengine_bow_decay_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        bow_release_ms() {
            const ret = wasm.wasmmodalengine_bow_release_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        bow_sustain() {
            const ret = wasm.wasmmodalengine_bow_sustain(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        brightness() {
            const ret = wasm.wasmmodalengine_brightness(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        continuous_fade() {
            const ret = wasm.wasmmodalengine_continuous_fade(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        continuous_pitch() {
            const ret = wasm.wasmmodalengine_continuous_pitch(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        continuous_q() {
            const ret = wasm.wasmmodalengine_continuous_q(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {string}
         */
        current_instrument() {
            let deferred1_0;
            let deferred1_1;
            try {
                const ret = wasm.wasmmodalengine_current_instrument(this.__wbg_ptr);
                deferred1_0 = ret[0];
                deferred1_1 = ret[1];
                return getStringFromWasm0(ret[0], ret[1]);
            } finally {
                wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        decay() {
            const ret = wasm.wasmmodalengine_decay(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {string}
         */
        exciter_mode() {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_exciter_mode(this.__wbg_ptr);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @param {string} id
         * @returns {number}
         */
        get_param_f32(id) {
            const ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_get_param_f32(this.__wbg_ptr, ptr0, len0);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        impact_hardness() {
            const ret = wasm.wasmmodalengine_impact_hardness(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {string}
         */
        instruments_json() {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_instruments_json(this.__wbg_ptr);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        material() {
            const ret = wasm.wasmmodalengine_material(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        mic_gain() {
            const ret = wasm.wasmmodalengine_mic_gain(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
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
         * @param {string} library_json
         */
        constructor(library_json) {
            const ptr0 = passStringToWasm0(library_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_new(ptr0, len0);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            this.__wbg_ptr = ret[0];
            WasmModalEngineFinalization.register(this, this.__wbg_ptr, this);
            return this;
        }
        /**
         * @returns {number}
         */
        noise_attack_ms() {
            const ret = wasm.wasmmodalengine_noise_attack_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        noise_decay_ms() {
            const ret = wasm.wasmmodalengine_noise_decay_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        noise_release_ms() {
            const ret = wasm.wasmmodalengine_noise_release_ms(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        noise_sustain() {
            const ret = wasm.wasmmodalengine_noise_sustain(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * `melo_api::ModalEngine::note_frequency`.
         * @param {number} nPer
         * @param {number} nGen
         * @returns {number}
         */
        note_frequency(nPer, nGen) {
            const ret = wasm.wasmmodalengine_note_frequency(this.__wbg_ptr, nPer, nGen);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @param {number} note
         * @returns {string}
         */
        note_off_2032(note) {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_note_off_2032(this.__wbg_ptr, note);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        note_off_decay() {
            const ret = wasm.wasmmodalengine_note_off_decay(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @param {number} note
         * @param {number} velocity
         * @returns {string}
         */
        note_on_2032(note, velocity) {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_note_on_2032(this.__wbg_ptr, note, velocity);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        output_volume() {
            const ret = wasm.wasmmodalengine_output_volume(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {string}
         */
        param_schema_json() {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmmodalengine_param_schema_json(this.__wbg_ptr);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        pluck_position() {
            const ret = wasm.wasmmodalengine_pluck_position(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        pluck_size() {
            const ret = wasm.wasmmodalengine_pluck_size(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * Prepare through the same exact snapshot adapter as the native instrument.
         * @param {string} json
         * @returns {string}
         */
        prepare_realtime_snapshot_json(json) {
            let deferred3_0;
            let deferred3_1;
            try {
                const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
                const len0 = WASM_VECTOR_LEN;
                const ret = wasm.wasmmodalengine_prepare_realtime_snapshot_json(this.__wbg_ptr, ptr0, len0);
                var ptr2 = ret[0];
                var len2 = ret[1];
                if (ret[3]) {
                    ptr2 = 0; len2 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred3_0 = ptr2;
                deferred3_1 = len2;
                return getStringFromWasm0(ptr2, len2);
            } finally {
                wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
            }
        }
        /**
         * @returns {number}
         */
        prime_limit() {
            const ret = wasm.wasmmodalengine_prime_limit(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @param {number} frames
         * @returns {Float32Array}
         */
        render_interleaved(frames) {
            const ret = wasm.wasmmodalengine_render_interleaved(this.__wbg_ptr, frames);
            var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
            wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
            return v1;
        }
        /**
         * @param {Float32Array} left
         * @param {Float32Array} right
         */
        render_stereo_into(left, right) {
            var ptr0 = passArrayF32ToWasm0(left, wasm.__wbindgen_malloc);
            var len0 = WASM_VECTOR_LEN;
            var ptr1 = passArrayF32ToWasm0(right, wasm.__wbindgen_malloc);
            var len1 = WASM_VECTOR_LEN;
            wasm.wasmmodalengine_render_stereo_into(this.__wbg_ptr, ptr0, len0, left, ptr1, len1, right);
        }
        /**
         * @returns {number}
         */
        reverb_damping() {
            const ret = wasm.wasmmodalengine_reverb_damping(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        reverb_mix() {
            const ret = wasm.wasmmodalengine_reverb_mix(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        reverb_room_size() {
            const ret = wasm.wasmmodalengine_reverb_room_size(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @param {number} value
         */
        set_arousal(value) {
            const ret = wasm.wasmmodalengine_set_arousal(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} value
         */
        set_body_model(value) {
            const ptr0 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_body_model(this.__wbg_ptr, ptr0, len0);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_body_xfade(value) {
            const ret = wasm.wasmmodalengine_set_body_xfade(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_bow_attack_ms(value) {
            const ret = wasm.wasmmodalengine_set_bow_attack_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_bow_decay_ms(value) {
            const ret = wasm.wasmmodalengine_set_bow_decay_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_bow_release_ms(value) {
            const ret = wasm.wasmmodalengine_set_bow_release_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_bow_sustain(value) {
            const ret = wasm.wasmmodalengine_set_bow_sustain(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_brightness(value) {
            const ret = wasm.wasmmodalengine_set_brightness(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_continuous_fade(value) {
            const ret = wasm.wasmmodalengine_set_continuous_fade(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_continuous_pitch(value) {
            const ret = wasm.wasmmodalengine_set_continuous_pitch(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_continuous_q(value) {
            const ret = wasm.wasmmodalengine_set_continuous_q(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_decay(value) {
            const ret = wasm.wasmmodalengine_set_decay(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} value
         */
        set_exciter_mode(value) {
            const ptr0 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_exciter_mode(this.__wbg_ptr, ptr0, len0);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_impact_hardness(value) {
            const ret = wasm.wasmmodalengine_set_impact_hardness(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} name
         */
        set_instrument(name) {
            const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_instrument(this.__wbg_ptr, ptr0, len0);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} json
         */
        set_live_melo_sound_json(json) {
            const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_live_melo_sound_json(this.__wbg_ptr, ptr0, len0);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} gain
         */
        set_master(gain) {
            const ret = wasm.wasmmodalengine_set_master(this.__wbg_ptr, gain);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_material(value) {
            const ret = wasm.wasmmodalengine_set_material(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_mic_gain(value) {
            const ret = wasm.wasmmodalengine_set_mic_gain(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_noise_attack_ms(value) {
            const ret = wasm.wasmmodalengine_set_noise_attack_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_noise_decay_ms(value) {
            const ret = wasm.wasmmodalengine_set_noise_decay_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_noise_release_ms(value) {
            const ret = wasm.wasmmodalengine_set_noise_release_ms(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_noise_sustain(value) {
            const ret = wasm.wasmmodalengine_set_noise_sustain(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_note_off_decay(value) {
            const ret = wasm.wasmmodalengine_set_note_off_decay(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_output_volume(value) {
            const ret = wasm.wasmmodalengine_set_output_volume(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} id
         * @param {number} value
         */
        set_param_f32(id, value) {
            const ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_param_f32(this.__wbg_ptr, ptr0, len0, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_pluck_position(value) {
            const ret = wasm.wasmmodalengine_set_pluck_position(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_pluck_size(value) {
            const ret = wasm.wasmmodalengine_set_pluck_size(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_prime_limit(value) {
            const ret = wasm.wasmmodalengine_set_prime_limit(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_reverb_damping(value) {
            const ret = wasm.wasmmodalengine_set_reverb_damping(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_reverb_mix(value) {
            const ret = wasm.wasmmodalengine_set_reverb_mix(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_reverb_room_size(value) {
            const ret = wasm.wasmmodalengine_set_reverb_room_size(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} sample_rate
         */
        set_sample_rate(sample_rate) {
            const ret = wasm.wasmmodalengine_set_sample_rate(this.__wbg_ptr, sample_rate);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} x
         * @param {number} y
         */
        set_tone_diamond(x, y) {
            const ret = wasm.wasmmodalengine_set_tone_diamond(this.__wbg_ptr, x, y);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_tone_diamond_x(value) {
            const ret = wasm.wasmmodalengine_set_tone_diamond_x(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_tone_diamond_y(value) {
            const ret = wasm.wasmmodalengine_set_tone_diamond_y(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_tuning_generator_cents(value) {
            const ret = wasm.wasmmodalengine_set_tuning_generator_cents(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_tuning_period_cents(value) {
            const ret = wasm.wasmmodalengine_set_tuning_period_cents(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_tuning_reference_tone(value) {
            const ret = wasm.wasmmodalengine_set_tuning_reference_tone(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {string} temperament
         * @param {number} generator_cents
         * @param {number} period_cents
         * @param {number} reference_tone
         * @param {number} prime_limit
         * @param {number} tone_diamond_x
         * @param {number} tone_diamond_y
         */
        set_tuning_snapshot(temperament, generator_cents, period_cents, reference_tone, prime_limit, tone_diamond_x, tone_diamond_y) {
            const ptr0 = passStringToWasm0(temperament, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.wasmmodalengine_set_tuning_snapshot(this.__wbg_ptr, ptr0, len0, generator_cents, period_cents, reference_tone, prime_limit, tone_diamond_x, tone_diamond_y);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_vibrato_amount(value) {
            const ret = wasm.wasmmodalengine_set_vibrato_amount(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_vibrato_attack(value) {
            const ret = wasm.wasmmodalengine_set_vibrato_attack(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} value
         */
        set_vibrato_speed(value) {
            const ret = wasm.wasmmodalengine_set_vibrato_speed(this.__wbg_ptr, value);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @returns {number}
         */
        tone_diamond_x() {
            const ret = wasm.wasmmodalengine_tone_diamond_x(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        tone_diamond_y() {
            const ret = wasm.wasmmodalengine_tone_diamond_y(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        tuning_generator_cents() {
            const ret = wasm.wasmmodalengine_tuning_generator_cents(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        tuning_period_cents() {
            const ret = wasm.wasmmodalengine_tuning_period_cents(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        tuning_reference_tone() {
            const ret = wasm.wasmmodalengine_tuning_reference_tone(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        vibrato_amount() {
            const ret = wasm.wasmmodalengine_vibrato_amount(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        vibrato_attack() {
            const ret = wasm.wasmmodalengine_vibrato_attack(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
        /**
         * @returns {number}
         */
        vibrato_speed() {
            const ret = wasm.wasmmodalengine_vibrato_speed(this.__wbg_ptr);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            return ret[0];
        }
    }
    if (Symbol.dispose) WasmModalEngine.prototype[Symbol.dispose] = WasmModalEngine.prototype.free;
    exports.WasmModalEngine = WasmModalEngine;

    class WasmRealtimePlatformSession {
        __destroy_into_raw() {
            const ptr = this.__wbg_ptr;
            this.__wbg_ptr = 0;
            WasmRealtimePlatformSessionFinalization.unregister(this);
            return ptr;
        }
        free() {
            const ptr = this.__destroy_into_raw();
            wasm.__wbg_wasmrealtimeplatformsession_free(ptr, 0);
        }
        /**
         * @param {string} route
         * @param {string} mode
         */
        connect(route, mode) {
            const ptr0 = passStringToWasm0(route, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(mode, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ret = wasm.wasmrealtimeplatformsession_connect(this.__wbg_ptr, ptr0, len0, ptr1, len1);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        disconnect() {
            wasm.wasmrealtimeplatformsession_disconnect(this.__wbg_ptr);
        }
        /**
         * @param {bigint} voice_id
         */
        end_voice(voice_id) {
            const ret = wasm.wasmrealtimeplatformsession_end_voice(this.__wbg_ptr, voice_id);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @param {number} max_voices
         * @param {number} queue_capacity
         */
        constructor(max_voices, queue_capacity) {
            const ret = wasm.wasmrealtimeplatformsession_new(max_voices, queue_capacity);
            if (ret[2]) {
                throw takeFromExternrefTable0(ret[1]);
            }
            this.__wbg_ptr = ret[0];
            WasmRealtimePlatformSessionFinalization.register(this, this.__wbg_ptr, this);
            return this;
        }
        /**
         * @returns {string}
         */
        reset_json() {
            let deferred2_0;
            let deferred2_1;
            try {
                const ret = wasm.wasmrealtimeplatformsession_reset_json(this.__wbg_ptr);
                var ptr1 = ret[0];
                var len1 = ret[1];
                if (ret[3]) {
                    ptr1 = 0; len1 = 0;
                    throw takeFromExternrefTable0(ret[2]);
                }
                deferred2_0 = ptr1;
                deferred2_1 = len1;
                return getStringFromWasm0(ptr1, len1);
            } finally {
                wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
            }
        }
        /**
         * @param {bigint} voice_id
         * @param {string} note_on_packets_json
         * @param {string} note_off_packets_json
         */
        start_voice(voice_id, note_on_packets_json, note_off_packets_json) {
            const ptr0 = passStringToWasm0(note_on_packets_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(note_off_packets_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ret = wasm.wasmrealtimeplatformsession_start_voice(this.__wbg_ptr, voice_id, ptr0, len0, ptr1, len1);
            if (ret[1]) {
                throw takeFromExternrefTable0(ret[0]);
            }
        }
        /**
         * @returns {string | undefined}
         */
        take_next_json() {
            const ret = wasm.wasmrealtimeplatformsession_take_next_json(this.__wbg_ptr);
            if (ret[3]) {
                throw takeFromExternrefTable0(ret[2]);
            }
            let v1;
            if (ret[0] !== 0) {
                v1 = getStringFromWasm0(ret[0], ret[1]).slice();
                wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
            }
            return v1;
        }
    }
    if (Symbol.dispose) WasmRealtimePlatformSession.prototype[Symbol.dispose] = WasmRealtimePlatformSession.prototype.free;
    exports.WasmRealtimePlatformSession = WasmRealtimePlatformSession;

    /**
     * The 2032 note number at lattice position `(nPer, nGen)`, or `undefined`
     * when the 2032 note table holds no note there.
     * @param {number} nPer
     * @param {number} nGen
     * @returns {number | undefined}
     */
    function dtf0_note_for_period_generator(nPer, nGen) {
        const ret = wasm.dtf0_note_for_period_generator(nPer, nGen);
        return ret === 0xFFFFFF ? undefined : ret;
    }
    exports.dtf0_note_for_period_generator = dtf0_note_for_period_generator;

    /**
     * Whether the note class at `nGen` is diatonic (a natural; nGen in [-3, +3]).
     * @param {number} nGen
     * @returns {boolean}
     */
    function is_diatonic(nGen) {
        const ret = wasm.is_diatonic(nGen);
        return ret !== 0;
    }
    exports.is_diatonic = is_diatonic;

    /**
     * MeloPresto Sound catalog entries of the given library text, as JSON. The
     * library text has the form [`WasmModalEngine::new`] takes.
     * @param {string} library_json
     * @returns {string}
     */
    function melo_sound_catalog_entries_json(library_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(library_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_catalog_entries_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_sound_catalog_entries_json = melo_sound_catalog_entries_json;

    /**
     * Full MeloPresto Sound DTOs of the given library text, as JSON.
     * @param {string} library_json
     * @returns {string}
     */
    function melo_sound_catalog_sounds_json(library_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(library_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_catalog_sounds_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_sound_catalog_sounds_json = melo_sound_catalog_sounds_json;

    /**
     * Parse DTO JSON and export normalized canonical MeloPresto Sound JSON through `melo-api`.
     * @param {string} dto_json
     * @returns {string}
     */
    function melo_sound_export_json_from_dto_json(dto_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(dto_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_export_json_from_dto_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_sound_export_json_from_dto_json = melo_sound_export_json_from_dto_json;

    /**
     * Parse canonical MeloPresto Sound JSON through `melo-api` and return DTO JSON.
     * @param {string} contents
     * @returns {string}
     */
    function melo_sound_import_json_to_dto_json(contents) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(contents, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_import_json_to_dto_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_sound_import_json_to_dto_json = melo_sound_import_json_to_dto_json;

    /**
     * One full MeloPresto Sound DTO of the given library text, as JSON.
     * @param {string} library_json
     * @param {string} name
     * @returns {string}
     */
    function melo_sound_preset_json(library_json, name) {
        let deferred4_0;
        let deferred4_1;
        try {
            const ptr0 = passStringToWasm0(library_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_preset_json(ptr0, len0, ptr1, len1);
            var ptr3 = ret[0];
            var len3 = ret[1];
            if (ret[3]) {
                ptr3 = 0; len3 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred4_0 = ptr3;
            deferred4_1 = len3;
            return getStringFromWasm0(ptr3, len3);
        } finally {
            wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
        }
    }
    exports.melo_sound_preset_json = melo_sound_preset_json;

    /**
     * Validate canonical MeloPresto Sound JSON through `melo-api`, returning diagnostic JSON.
     * @param {string} contents
     * @returns {string}
     */
    function melo_sound_validate_json(contents) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(contents, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_sound_validate_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_sound_validate_json = melo_sound_validate_json;

    /**
     * The configuration of a newly authored staff, as JSON
     * (`melo_api::melo_staff_default_configuration_v3_json`).
     * @returns {string}
     */
    function melo_staff_default_configuration_v3_json() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.melo_staff_default_configuration_v3_json();
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    exports.melo_staff_default_configuration_v3_json = melo_staff_default_configuration_v3_json;

    /**
     * The initial reference of a newly authored composition, as JSON
     * (`melo_api::melo_staff_default_reference_timeline_v1_json`).
     * @returns {string}
     */
    function melo_staff_default_reference_timeline_v1_json() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.melo_staff_default_reference_timeline_v1_json();
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    exports.melo_staff_default_reference_timeline_v1_json = melo_staff_default_reference_timeline_v1_json;

    /**
     * A staff request assembled from configurations, a reference timeline and a
     * score time, each as JSON (`melo_api::melo_staff_request_v3_json`).
     * @param {string} configurations_json
     * @param {string} timeline_json
     * @param {string} at_json
     * @returns {string}
     */
    function melo_staff_request_v3_json(configurations_json, timeline_json, at_json) {
        let deferred5_0;
        let deferred5_1;
        try {
            const ptr0 = passStringToWasm0(configurations_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passStringToWasm0(timeline_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            const ptr2 = passStringToWasm0(at_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len2 = WASM_VECTOR_LEN;
            const ret = wasm.melo_staff_request_v3_json(ptr0, len0, ptr1, len1, ptr2, len2);
            var ptr4 = ret[0];
            var len4 = ret[1];
            if (ret[3]) {
                ptr4 = 0; len4 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred5_0 = ptr4;
            deferred5_1 = len4;
            return getStringFromWasm0(ptr4, len4);
        } finally {
            wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
        }
    }
    exports.melo_staff_request_v3_json = melo_staff_request_v3_json;

    /**
     * A staff state's generator and period widths in cents and its Reference
     * Pitch frequency in hertz, as JSON (`melo_api::melo_staff_state_v1_staff_metrics_json`).
     * @param {string} state_json
     * @returns {string}
     */
    function melo_staff_state_v1_staff_metrics_json(state_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(state_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.melo_staff_state_v1_staff_metrics_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.melo_staff_state_v1_staff_metrics_json = melo_staff_state_v1_staff_metrics_json;

    /**
     * The pack-dependent display label for the note class at coordinate `nGen`.
     * Errors (throws in JS) if `nGen` is outside the MeloPresto scope [-17, +17] or the
     * pack id is unknown.
     * @param {number} nGen
     * @param {string} pack_id
     * @returns {string}
     */
    function note_class_display_label(nGen, pack_id) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(pack_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.note_class_display_label(nGen, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.note_class_display_label = note_class_display_label;

    /**
     * The note of note class `n_gen` in octave `octave`, as JSON
     * `{"nPer": .., "nGen": ..}` (`melo_api::note_for_class_octave_json`). Errors
     * (throws in JS) on an out-of-scope `n_gen` or an octave whose note leaves
     * `i32` range.
     * @param {number} n_gen
     * @param {number} octave
     * @returns {string}
     */
    function note_for_class_octave_json(n_gen, octave) {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.note_for_class_octave_json(n_gen, octave);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    exports.note_for_class_octave_json = note_for_class_octave_json;

    /**
     * The bundled note-label pack ids, in display order.
     * @returns {string[]}
     */
    function note_label_pack_ids() {
        const ret = wasm.note_label_pack_ids();
        var v1 = getArrayJsValueFromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    exports.note_label_pack_ids = note_label_pack_ids;

    /**
     * The display label of the note at lattice point `(nPer, nGen)`: the pack's
     * class label followed by the octave number as a subscript with a subscript
     * minus sign (`Re₀`, `Fa₋₂`). Errors (throws in JS) on an out-of-scope `nGen`,
     * an octave outside `i32` range, or an unknown pack id.
     * @param {number} nPer
     * @param {number} nGen
     * @param {string} pack_id
     * @returns {string}
     */
    function note_name_display_label(nPer, nGen, pack_id) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(pack_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.note_name_display_label(nPer, nGen, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.note_name_display_label = note_name_display_label;

    /**
     * The octave number of the lattice point `(nPer, nGen)`. Errors on an
     * out-of-scope `nGen` or coordinates whose octave leaves `i32` range.
     * @param {number} nPer
     * @param {number} nGen
     * @returns {number}
     */
    function octave_number(nPer, nGen) {
        const ret = wasm.octave_number(nPer, nGen);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return ret[0];
    }
    exports.octave_number = octave_number;

    /**
     * The octave offset contributed by the `nGen` coordinate alone.
     * @param {number} nGen
     * @returns {number}
     */
    function octave_offset(nGen) {
        const ret = wasm.octave_offset(nGen);
        return ret;
    }
    exports.octave_offset = octave_offset;

    /**
     * Canonical song reader shared with native applications.
     * @param {string} input
     * @returns {string}
     */
    function song_validate_json(input) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(input, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.song_validate_json(ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.song_validate_json = song_validate_json;

    /**
     * Every universal default as one JSON object (`melo_api::universal_defaults_json`).
     * @returns {string}
     */
    function universal_defaults_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.universal_defaults_json();
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    exports.universal_defaults_json = universal_defaults_json;

    /**
     * The jammer button-field for a pane: canonical button outlines at the
     * Kernel's spacing for the given fingertip width (`melo_api::whobawi_pane_layout_json`).
     * @param {number} width
     * @param {number} height
     * @param {number} px_per_mm
     * @param {number} finger_width_mm
     * @param {boolean} mirrored
     * @param {number} anchor_n_gen
     * @param {number} anchor_octave
     * @returns {string}
     */
    function whobawi_pane_layout_json(width, height, px_per_mm, finger_width_mm, mirrored, anchor_n_gen, anchor_octave) {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.whobawi_pane_layout_json(width, height, px_per_mm, finger_width_mm, mirrored, anchor_n_gen, anchor_octave);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    exports.whobawi_pane_layout_json = whobawi_pane_layout_json;

    /**
     * The view anchors at which `whobawi_pane_layout_json` shows every note of
     * `notes_json` on the pane (`melo_api::whobawi_pane_view_anchors_for_notes_json`).
     * @param {number} width
     * @param {number} height
     * @param {number} px_per_mm
     * @param {number} finger_width_mm
     * @param {boolean} mirrored
     * @param {string} notes_json
     * @returns {string}
     */
    function whobawi_pane_view_anchors_for_notes_json(width, height, px_per_mm, finger_width_mm, mirrored, notes_json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(notes_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.whobawi_pane_view_anchors_for_notes_json(width, height, px_per_mm, finger_width_mm, mirrored, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.whobawi_pane_view_anchors_for_notes_json = whobawi_pane_view_anchors_for_notes_json;

    /**
     * The notes a fingertip sounds when the centre of its touch is at `(x, y)`
     * on a layout from `whobawi_pane_layout_json` (`melo_api::whobawi_touch_hits_json`).
     * @param {string} layout_json
     * @param {number} x
     * @param {number} y
     * @returns {string}
     */
    function whobawi_touch_hits_json(layout_json, x, y) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(layout_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.whobawi_touch_hits_json(ptr0, len0, x, y);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    exports.whobawi_touch_hits_json = whobawi_touch_hits_json;

    /**
     * The lattice point at a row and column of the note layout, as JSON
     * `{"nPer": .., "nGen": ..}` (`melo_api::wicki_layout_lattice_point`).
     * @param {number} row
     * @param {number} column
     * @returns {string}
     */
    function wicki_layout_lattice_point_json(row, column) {
        let deferred2_0;
        let deferred2_1;
        try {
            const ret = wasm.wicki_layout_lattice_point_json(row, column);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    exports.wicki_layout_lattice_point_json = wicki_layout_lattice_point_json;
    function __wbg_get_imports() {
        const import0 = {
            __proto__: null,
            __wbg___wbindgen_copy_to_typed_array_c5728021fabd0236: function(arg0, arg1, arg2) {
                new Uint8Array(arg2.buffer, arg2.byteOffset, arg2.byteLength).set(getArrayU8FromWasm0(arg0, arg1));
            },
            __wbg___wbindgen_throw_ea4887a5f8f9a9db: function(arg0, arg1) {
                throw new Error(getStringFromWasm0(arg0, arg1));
            },
            __wbg_new_2e117a478906f062: function() {
                const ret = new Object();
                return ret;
            },
            __wbg_new_e66a4b7758dd2e5c: function(arg0, arg1) {
                const ret = new Error(getStringFromWasm0(arg0, arg1));
                return ret;
            },
            __wbg_parse_1f9d3f9cbc8a7da2: function() { return handleError(function (arg0, arg1) {
                const ret = JSON.parse(getStringFromWasm0(arg0, arg1));
                return ret;
            }, arguments); },
            __wbg_set_4564f7dc44fcb0c9: function() { return handleError(function (arg0, arg1, arg2) {
                const ret = Reflect.set(arg0, arg1, arg2);
                return ret;
            }, arguments); },
            __wbindgen_cast_0000000000000001: function(arg0, arg1) {
                // Cast intrinsic for `Ref(String) -> Externref`.
                const ret = getStringFromWasm0(arg0, arg1);
                return ret;
            },
            __wbindgen_init_externref_table: function() {
                const table = wasm.__wbindgen_externrefs;
                const offset = table.grow(4);
                table.set(0, undefined);
                table.set(offset + 0, undefined);
                table.set(offset + 1, null);
                table.set(offset + 2, true);
                table.set(offset + 3, false);
            },
        };
        return {
            __proto__: null,
            "./melo_wasm_bg.js": import0,
        };
    }

    const WasmModalEngineFinalization = (typeof FinalizationRegistry === 'undefined')
        ? { register: () => {}, unregister: () => {} }
        : new FinalizationRegistry(ptr => wasm.__wbg_wasmmodalengine_free(ptr, 1));
    const WasmRealtimePlatformSessionFinalization = (typeof FinalizationRegistry === 'undefined')
        ? { register: () => {}, unregister: () => {} }
        : new FinalizationRegistry(ptr => wasm.__wbg_wasmrealtimeplatformsession_free(ptr, 1));

    function addToExternrefTable0(obj) {
        const idx = wasm.__externref_table_alloc();
        wasm.__wbindgen_externrefs.set(idx, obj);
        return idx;
    }

    function getArrayF32FromWasm0(ptr, len) {
        ptr = ptr >>> 0;
        return getFloat32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
    }

    function getArrayJsValueFromWasm0(ptr, len) {
        ptr = ptr >>> 0;
        const mem = getDataViewMemory0();
        const result = [];
        for (let i = ptr; i < ptr + 4 * len; i += 4) {
            result.push(wasm.__wbindgen_externrefs.get(mem.getUint32(i, true)));
        }
        wasm.__externref_drop_slice(ptr, len);
        return result;
    }

    function getArrayU8FromWasm0(ptr, len) {
        ptr = ptr >>> 0;
        return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
    }

    let cachedDataViewMemory0 = null;
    function getDataViewMemory0() {
        if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
            cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
        }
        return cachedDataViewMemory0;
    }

    let cachedFloat32ArrayMemory0 = null;
    function getFloat32ArrayMemory0() {
        if (cachedFloat32ArrayMemory0 === null || cachedFloat32ArrayMemory0.byteLength === 0) {
            cachedFloat32ArrayMemory0 = new Float32Array(wasm.memory.buffer);
        }
        return cachedFloat32ArrayMemory0;
    }

    function getStringFromWasm0(ptr, len) {
        return decodeText(ptr >>> 0, len);
    }

    let cachedUint8ArrayMemory0 = null;
    function getUint8ArrayMemory0() {
        if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
            cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
        }
        return cachedUint8ArrayMemory0;
    }

    function handleError(f, args) {
        try {
            return f.apply(this, args);
        } catch (e) {
            const idx = addToExternrefTable0(e);
            wasm.__wbindgen_exn_store(idx);
        }
    }

    function passArrayF32ToWasm0(arg, malloc) {
        const ptr = malloc(arg.length * 4, 4) >>> 0;
        getFloat32ArrayMemory0().set(arg, ptr / 4);
        WASM_VECTOR_LEN = arg.length;
        return ptr;
    }

    function passStringToWasm0(arg, malloc, realloc) {
        if (realloc === undefined) {
            const buf = cachedTextEncoder.encode(arg);
            const ptr = malloc(buf.length, 1) >>> 0;
            getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
            WASM_VECTOR_LEN = buf.length;
            return ptr;
        }

        let len = arg.length;
        let ptr = malloc(len, 1) >>> 0;

        const mem = getUint8ArrayMemory0();

        let offset = 0;

        for (; offset < len; offset++) {
            const code = arg.charCodeAt(offset);
            if (code > 0x7F) break;
            mem[ptr + offset] = code;
        }
        if (offset !== len) {
            if (offset !== 0) {
                arg = arg.slice(offset);
            }
            ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
            const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
            const ret = cachedTextEncoder.encodeInto(arg, view);

            offset += ret.written;
            ptr = realloc(ptr, len, offset, 1) >>> 0;
        }

        WASM_VECTOR_LEN = offset;
        return ptr;
    }

    function takeFromExternrefTable0(idx) {
        const value = wasm.__wbindgen_externrefs.get(idx);
        wasm.__externref_table_dealloc(idx);
        return value;
    }

    let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
    cachedTextDecoder.decode();
    function decodeText(ptr, len) {
        return cachedTextDecoder.decode(getUint8ArrayMemory0().subarray(ptr, ptr + len));
    }

    const cachedTextEncoder = new TextEncoder();

    if (!('encodeInto' in cachedTextEncoder)) {
        cachedTextEncoder.encodeInto = function (arg, view) {
            const buf = cachedTextEncoder.encode(arg);
            view.set(buf);
            return {
                read: arg.length,
                written: buf.length
            };
        };
    }

    let WASM_VECTOR_LEN = 0;

    let wasmModule, wasmInstance, wasm;
    function __wbg_finalize_init(instance, module) {
        wasmInstance = instance;
        wasm = instance.exports;
        wasmModule = module;
        cachedDataViewMemory0 = null;
        cachedFloat32ArrayMemory0 = null;
        cachedUint8ArrayMemory0 = null;
        wasm.__wbindgen_start();
        return wasm;
    }

    async function __wbg_load(module, imports) {
        if (typeof Response === 'function' && module instanceof Response) {
            if (typeof WebAssembly.instantiateStreaming === 'function') {
                try {
                    return await WebAssembly.instantiateStreaming(module, imports);
                } catch (e) {
                    const validResponse = module.ok && expectedResponseType(module.type);

                    if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                        console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                    } else { throw e; }
                }
            }

            const bytes = await module.arrayBuffer();
            return await WebAssembly.instantiate(bytes, imports);
        } else {
            const instance = await WebAssembly.instantiate(module, imports);

            if (instance instanceof WebAssembly.Instance) {
                return { instance, module };
            } else {
                return instance;
            }
        }

        function expectedResponseType(type) {
            switch (type) {
                case 'basic': case 'cors': case 'default': return true;
            }
            return false;
        }
    }

    function initSync(module) {
        if (wasm !== undefined) return wasm;


        if (module !== undefined) {
            if (Object.getPrototypeOf(module) === Object.prototype) {
                ({module} = module)
            } else {
                console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
            }
        }

        const imports = __wbg_get_imports();
        if (!(module instanceof WebAssembly.Module)) {
            module = new WebAssembly.Module(module);
        }
        const instance = new WebAssembly.Instance(module, imports);
        return __wbg_finalize_init(instance, module);
    }

    async function __wbg_init(module_or_path) {
        if (wasm !== undefined) return wasm;


        if (module_or_path !== undefined) {
            if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
                ({module_or_path} = module_or_path)
            } else {
                console.warn('using deprecated parameters for the initialization function; pass a single object instead')
            }
        }

        if (module_or_path === undefined && script_src !== undefined) {
            module_or_path = script_src.replace(/\.js$/, "_bg.wasm");
        }
        const imports = __wbg_get_imports();

        if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
            throw new Error('MeloPresto worklet requires direct WASM bytes.');
        }

        const { instance, module } = await __wbg_load(await module_or_path, imports);

        return __wbg_finalize_init(instance, module);
    }

    return Object.assign(__wbg_init, { initSync }, exports);
})({ __proto__: null });


class MeloProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super(options);
        this._ready = false;
        this._queue = [];
        this._reportedNonZero = false;
        const processorOptions = (options && options.processorOptions) || {};
        const wasmBytes = processorOptions.wasmBytes;
        const libraryJson = processorOptions.libraryJson;
        const sampleRateHz = processorOptions.sampleRate || sampleRate;
        if (!wasmBytes) {
            this.port.postMessage({ type: "error", message: "Missing MeloPresto WASM bytes." });
            return;
        }
        if (!libraryJson) {
            this.port.postMessage({ type: "error", message: "Missing MeloPresto Sound library text." });
            return;
        }
        wasm_bindgen({ module_or_path: new Uint8Array(wasmBytes) }).then(() => {
            this._engine = new wasm_bindgen.WasmModalEngine(libraryJson);
            if (sampleRateHz) this._engine.set_sample_rate(sampleRateHz);
            this._ready = true;
            this.port.postMessage({
                type: "ready",
                instruments_json: this._engine.instruments_json(),
                current_instrument: this._engine.current_instrument(),
                param_schema_json: this._engine.param_schema_json()
            });
            for (const msg of this._queue.splice(0)) this._handleMessage(msg);
        }).catch((err) => {
            this.port.postMessage({ type: "error", message: String(err && err.message ? err.message : err) });
        });
        this.port.onmessage = (event) => {
            if (!this._ready) this._queue.push(event.data);
            else this._handleMessage(event.data);
        };
    }

    _handleMessage(msg) {
        if (!msg || !this._engine) return;
        try {
            if (msg.type === "note_on") this._engine.note_on_2032(msg.note, msg.velocity);
            else if (msg.type === "note_off") this._engine.note_off_2032(msg.note);
            else if (msg.type === "all_off") this._engine.all_off();
            else if (msg.type === "call") {
                const fn = this._engine[msg.method];
                if (typeof fn !== "function") throw new Error("Unknown MeloPresto worklet method: " + msg.method);
                fn.apply(this._engine, msg.args || []);
            }
        } catch (err) {
            this.port.postMessage({ type: "error", message: String(err && err.message ? err.message : err) });
        }
    }

    process(_inputs, outputs) {
        const output = outputs[0];
        if (!output || !this._ready || !this._engine) return true;
        const left = output[0];
        if (!left) return true;
        const right = output[1] || left;
        this._engine.render_stereo_into(left, right);
        if (!this._reportedNonZero) {
            for (let i = 0; i < left.length; i += 1) {
                if (Math.abs(left[i]) > 0.000001 || Math.abs(right[i]) > 0.000001) {
                    this._reportedNonZero = true;
                    this.port.postMessage({ type: "rendered_nonzero" });
                    break;
                }
            }
        }
        return true;
    }
}

registerProcessor("melo-processor", MeloProcessor);
