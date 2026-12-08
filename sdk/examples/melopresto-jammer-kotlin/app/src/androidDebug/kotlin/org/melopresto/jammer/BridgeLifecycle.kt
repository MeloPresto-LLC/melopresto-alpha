// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Intent
import android.util.Log

private const val DebugParamBridgeExtra = "org.melopresto.jammer.DEBUG_PARAM_BRIDGE"
private const val DebugParamBridgePortExtra = "org.melopresto.jammer.DEBUG_PARAM_BRIDGE_PORT"
private const val DefaultDebugParamBridgePort = 8787
private const val BridgeLifecycleLogTag = "MeloSimBridge"

private var activeBridgeServer: MeloSimBridgeServer? = null

internal fun maybeStartJammerDebugBridge(intent: Intent, engine: JammerAudioEngine?) {
    if (engine == null || !intent.getBooleanExtra(DebugParamBridgeExtra, false)) {
        return
    }
    if (activeBridgeServer != null) {
        return
    }
    val requestedPort = intent.getIntExtra(DebugParamBridgePortExtra, DefaultDebugParamBridgePort)
    val port = requestedPort.takeIf { it in 1..65535 } ?: DefaultDebugParamBridgePort
    try {
        val server = MeloSimBridgeServer(port, MeloSimDebugBridgeNative(engine))
        server.start()
        activeBridgeServer = server
        Log.i(BridgeLifecycleLogTag, "MeloSim debug bridge listening on 127.0.0.1:$port")
    } catch (error: Throwable) {
        Log.w(BridgeLifecycleLogTag, "Unable to start MeloSim debug bridge", error)
    }
}

/**
 * Stops the debug bridge server, releasing its reference to the audio engine.
 * MainActivity calls this in the same teardown that destroys the engine —
 * before destroy(), so the bridge's worker threads stop issuing native calls
 * against a handle that is about to be freed. Safe to call when no bridge is
 * running. A recreated Activity restarts the bridge via
 * [maybeStartJammerDebugBridge].
 */
internal fun stopJammerDebugBridge() {
    val server = activeBridgeServer ?: return
    activeBridgeServer = null
    try {
        server.stop(BridgeStopTimeoutMillis)
        Log.i(BridgeLifecycleLogTag, "MeloSim debug bridge stopped")
    } catch (error: Throwable) {
        Log.w(BridgeLifecycleLogTag, "Error stopping MeloSim debug bridge", error)
    }
}

private const val BridgeStopTimeoutMillis = 1_000
