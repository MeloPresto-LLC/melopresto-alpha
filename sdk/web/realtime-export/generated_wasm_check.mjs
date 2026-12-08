// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";

const bindingUrl = new URL("../melo-sound/wasm/melo_wasm.js", import.meta.url);
const moduleUrl = new URL("../melo-sound/wasm/melo_wasm_bg.wasm", import.meta.url);
const binding = await readFile(bindingUrl, "utf8");
vm.runInThisContext(`${binding}\nglobalThis.__meloWasmCheck = wasm_bindgen;`, { filename: bindingUrl.pathname });
const wasmBytes = await readFile(moduleUrl);
globalThis.__meloWasmCheck.initSync({ module: wasmBytes });

const session = new globalThis.__meloWasmCheck.WasmRealtimePlatformSession(2, 3);
session.connect("browser-check", "native_osc");
session.start_voice(1n, "[[111,110]]", "[[111,102,102]]");
assert.equal(JSON.parse(session.take_next_json()).kind, "NoteStart");
session.end_voice(1n);
assert.equal(JSON.parse(session.take_next_json()).kind, "Release");
session.free();
delete globalThis.__meloWasmCheck;

console.log("generated WebAssembly real-time lifecycle check passed");
