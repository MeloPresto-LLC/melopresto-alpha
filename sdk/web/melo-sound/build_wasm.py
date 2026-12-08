#!/usr/bin/env python3
"""Build the browser-facing melo-wasm bundle.

This is the reproducible Rust-to-WASM step used by build_prototype.py.
"""

import os
import shutil
import subprocess


HERE = os.path.dirname(os.path.abspath(__file__))                 # .../sdk/web/melo-sound
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))      # repo root (sdk/web/melo-sound -> 3 up)
RUST_ROOT = os.path.join(ROOT, "Libraries", "melo")
OUT = os.path.join(HERE, "wasm")
WASM = os.path.join(RUST_ROOT, "target", "wasm32-unknown-unknown", "release", "melo_wasm.wasm")
JS_OUT = os.path.join(OUT, "melo_wasm.js")
WORKLET_OUT = os.path.join(OUT, "melo_sim_worklet.js")
GENERATED_HEADER = """// GENERATED SDK DEMO SUPPORT FILE.
// Source: Libraries/melo/crates/melo-wasm and wasm-bindgen.
// Rebuild: python3 sdk/web/melo-sound/build_wasm.py
// Do not hand-edit this generated binding; edit Rust sources or the generator.
"""


WORKLET_HEADER = """// GENERATED SDK DEMO SUPPORT FILE.
// Source: sdk/web/melo-sound/build_wasm.py and sdk/web/melo-sound/wasm/melo_wasm.js.
// Rebuild: python3 sdk/web/melo-sound/build_wasm.py
// Do not hand-edit this generated worklet; edit Rust sources or the generator.
"""


WORKLET_TEXT_CODEC_FALLBACK = """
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
                out += "\\uFFFD";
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
"""


WORKLET_PROCESSOR = """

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
"""


def find_wasm_bindgen():
    candidates = [
        shutil.which("wasm-bindgen"),
        os.path.expanduser("~/.cargo/bin/wasm-bindgen"),
    ]
    for candidate in candidates:
        if candidate and os.path.exists(candidate) and os.access(candidate, os.X_OK):
            return candidate
    raise SystemExit(
        "wasm-bindgen was not found; install it with "
        "`cargo install wasm-bindgen-cli --version 0.2.125`"
    )


def write_worklet(js):
    direct_only = js.replace(
        """        if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
            module_or_path = fetch(module_or_path);
        }
""",
        """        if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
            throw new Error('MeloPresto worklet requires direct WASM bytes.');
        }
""",
    )
    if direct_only == js:
        raise SystemExit("wasm-bindgen init shape changed; update worklet glue generation")
    worklet = WORKLET_HEADER + WORKLET_TEXT_CODEC_FALLBACK + direct_only + WORKLET_PROCESSOR
    forbidden = ["importScripts", "fetch(", "SharedArrayBuffer", "WASM_B64", "const __B="]
    hits = [token for token in forbidden if token in worklet]
    if hits:
        raise SystemExit("forbidden worklet token(s): " + ", ".join(hits))
    with open(WORKLET_OUT, "w", encoding="utf-8") as f:
        f.write(worklet)


os.makedirs(OUT, exist_ok=True)
subprocess.run(
    ["cargo", "build", "--release", "--target", "wasm32-unknown-unknown", "-p", "melo-wasm"],
    cwd=RUST_ROOT,
    check=True,
)
subprocess.run(
    [find_wasm_bindgen(), WASM, "--out-dir", OUT, "--target", "no-modules"],
    cwd=ROOT,
    check=True,
)
with open(JS_OUT, encoding="utf-8") as f:
    js = f.read()
if "GENERATED SDK DEMO SUPPORT FILE" not in "\n".join(js.splitlines()[:6]):
    with open(JS_OUT, "w", encoding="utf-8") as f:
        f.write(GENERATED_HEADER + js)
    js = GENERATED_HEADER + js
write_worklet(js)
print("built sdk/web/melo-sound/wasm/melo_wasm.js, melo_wasm_bg.wasm, and melo_sim_worklet.js")
