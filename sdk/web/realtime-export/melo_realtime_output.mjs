// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

export class BrowserRealtimeOutput {
  constructor(session, options = {}) {
    this.session = session;
    this.requestMidiAccess = options.requestMidiAccess ?? globalThis.navigator?.requestMIDIAccess?.bind(globalThis.navigator);
    this.WebSocketClass = options.WebSocketClass ?? globalThis.WebSocket;
    this.onStatus = options.onStatus ?? (() => {});
    this.midiAccess = null;
    this.sink = null;
    this.route = null;
    this.lifecycleCleanup = [];
  }

  async midiDestinations() {
    if (!this.requestMidiAccess) {
      this.onStatus("Web MIDI is unsupported in this browser.", "unsupported");
      return [];
    }
    try {
      this.midiAccess = await this.requestMidiAccess({ sysex: true });
      return Array.from(this.midiAccess.outputs.values(), output => ({
        id: output.id,
        name: output.name ?? output.id,
        modes: ["legacy_midi1_basic", "legacy_midi1_mpe", "legacy_midi1_mts"],
      }));
    } catch (error) {
      this.onStatus(`Web MIDI permission was denied: ${error.message ?? error}`, "permission-denied");
      return [];
    }
  }

  async connectMidi(id, mode) {
    if (mode === "native_midi2" || mode === "legacy_midi2") {
      throw new Error("This browser exposes Web MIDI 1 only; choose a MIDI 1 or OSC destination.");
    }
    if (!this.midiAccess) await this.midiDestinations();
    const output = this.midiAccess?.outputs.get(id);
    if (!output) throw new Error(`MIDI destination is unavailable: ${id}`);
    await output.open?.();
    this.route = `midi:${id}`;
    this.sink = {
      send: packet => output.send(packet),
      close: () => output.close?.(),
    };
    this.session.connect(this.route, mode);
    this.onStatus(`Connected to ${output.name ?? id}.`, "connected");
  }

  async connectOsc(url, mode = "native_osc") {
    if (!this.WebSocketClass) throw new Error("WebSocket is unsupported in this browser.");
    if (mode !== "native_osc" && mode !== "legacy_osc_mapped") {
      throw new Error("OSC-over-WebSocket requires an OSC output mode.");
    }
    const socket = new this.WebSocketClass(url);
    socket.binaryType = "arraybuffer";
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", () => reject(new Error(`OSC WebSocket failed: ${url}`)), { once: true });
    });
    this.route = `osc-ws:${url}`;
    this.sink = {
      send: packet => socket.send(packet),
      close: () => socket.close(),
    };
    this.session.connect(this.route, mode);
    this.onStatus(`Connected to ${url}.`, "connected");
  }

  drain() {
    for (;;) {
      const json = this.session.take_next_json();
      if (json == null) return;
      this.sendDispatch(JSON.parse(json));
    }
  }

  reset() {
    const releases = JSON.parse(this.session.reset_json());
    for (const dispatch of releases) this.sendDispatch(dispatch);
  }

  disconnect() {
    if (this.sink) this.reset();
    this.sink?.close();
    this.sink = null;
    this.route = null;
    this.session.disconnect();
    this.onStatus("Disconnected.", "disconnected");
  }

  installLifecycle(documentObject = globalThis.document, windowObject = globalThis.window) {
    const reset = () => {
      if (this.sink) this.reset();
    };
    const visibility = () => {
      if (documentObject.visibilityState !== "visible") reset();
    };
    const listeners = [
      [documentObject, "visibilitychange", visibility],
      [windowObject, "blur", reset],
      [windowObject, "pagehide", reset],
      [windowObject, "pointercancel", reset],
    ];
    for (const [target, event, listener] of listeners) {
      target?.addEventListener?.(event, listener);
      this.lifecycleCleanup.push(() => target?.removeEventListener?.(event, listener));
    }
  }

  removeLifecycle() {
    for (const cleanup of this.lifecycleCleanup.splice(0)) cleanup();
  }

  sendDispatch(dispatch) {
    if (!this.sink || dispatch.route !== this.route) {
      throw new Error(`No connected sink for ${dispatch.route}.`);
    }
    for (const packet of dispatch.packets) this.sink.send(Uint8Array.from(packet));
  }
}
