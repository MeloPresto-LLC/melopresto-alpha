// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import test from "node:test";

import { BrowserRealtimeOutput } from "./melo_realtime_output.mjs";

class FakeSession {
  constructor() {
    this.connected = null;
    this.queue = [];
    this.releases = [];
    this.resetCount = 0;
    this.disconnected = false;
  }
  connect(route, mode) { this.connected = { route, mode }; }
  take_next_json() { return this.queue.length ? JSON.stringify(this.queue.shift()) : undefined; }
  reset_json() { this.resetCount += 1; return JSON.stringify(this.releases.splice(0)); }
  disconnect() { this.disconnected = true; }
}

class EventTargetFake {
  constructor() { this.listeners = new Map(); this.visibilityState = "visible"; }
  addEventListener(name, callback) { this.listeners.set(name, callback); }
  removeEventListener(name) { this.listeners.delete(name); }
  emit(name) { this.listeners.get(name)?.(); }
}

test("Web MIDI sends packet groups and rejects falsely advertised MIDI 2", async () => {
  const sent = [];
  const output = { id: "synth", name: "Known-good synth", send: value => sent.push([...value]) };
  const session = new FakeSession();
  const browser = new BrowserRealtimeOutput(session, {
    requestMidiAccess: async options => {
      assert.equal(options.sysex, true);
      return { outputs: new Map([[output.id, output]]) };
    },
  });
  const destinations = await browser.midiDestinations();
  assert.deepEqual(destinations[0].modes, ["legacy_midi1_basic", "legacy_midi1_mpe", "legacy_midi1_mts"]);
  await assert.rejects(() => browser.connectMidi("synth", "native_midi2"), /Web MIDI 1 only/);
  await browser.connectMidi("synth", "legacy_midi1_mpe");
  session.queue.push({ route: "midi:synth", packets: [[0x90, 60, 100]] });
  browser.drain();
  assert.deepEqual(sent, [[0x90, 60, 100]]);
});

test("focus loss sends releases and reconnect cannot replay stale motion", async () => {
  const sent = [];
  const output = { id: "synth", send: value => sent.push(new TextDecoder().decode(value)) };
  const session = new FakeSession();
  const browser = new BrowserRealtimeOutput(session, {
    requestMidiAccess: async () => ({ outputs: new Map([[output.id, output]]) }),
  });
  await browser.connectMidi("synth", "legacy_midi1_basic");
  session.releases.push({ route: "midi:synth", packets: [[...new TextEncoder().encode("release")]] });
  session.queue.push({ route: "midi:synth", packets: [[...new TextEncoder().encode("stale-motion")]] });
  const documentObject = new EventTargetFake();
  const windowObject = new EventTargetFake();
  browser.installLifecycle(documentObject, windowObject);
  windowObject.emit("blur");
  session.queue = [];
  browser.disconnect();
  assert.deepEqual(sent, ["release"]);
  assert.equal(session.resetCount, 2);
  assert.equal(session.disconnected, true);
});

test("permission denial is visible and OSC uses binary WebSocket packets", async () => {
  const statuses = [];
  const denied = new BrowserRealtimeOutput(new FakeSession(), {
    requestMidiAccess: async () => { throw new Error("blocked"); },
    onStatus: (message, kind) => statuses.push({ message, kind }),
  });
  assert.deepEqual(await denied.midiDestinations(), []);
  assert.equal(statuses[0].kind, "permission-denied");

  const sockets = [];
  class SocketFake {
    constructor(url) { this.url = url; this.sent = []; sockets.push(this); }
    addEventListener(name, callback) { if (name === "open") queueMicrotask(callback); }
    send(value) { this.sent.push([...value]); }
    close() {}
  }
  const session = new FakeSession();
  const osc = new BrowserRealtimeOutput(session, { WebSocketClass: SocketFake });
  await osc.connectOsc("ws://127.0.0.1:9001");
  session.queue.push({ route: "osc-ws:ws://127.0.0.1:9001", packets: [[47, 106, 105, 109, 115]] });
  osc.drain();
  assert.deepEqual(sockets[0].sent, [[47, 106, 105, 109, 115]]);
});
