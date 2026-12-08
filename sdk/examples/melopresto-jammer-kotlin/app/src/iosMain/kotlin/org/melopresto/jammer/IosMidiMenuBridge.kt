// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** A Compose-observable view of the native MIDI connection, with route labels supplied by Rust. */
class IosMidiMenuState {
    var destinations: List<JammerMenuOption> by mutableStateOf(emptyList())
        private set
    var selectedDestination: String? by mutableStateOf(null)
        private set
    var receivingSynths: List<JammerMenuOption> by mutableStateOf(emptyList())
        private set
    var selectedReceivingSynth: String? by mutableStateOf(null)
        private set
    var routes: List<JammerMenuOption> by mutableStateOf(emptyList())
        private set
    var selectedRoute: String? by mutableStateOf(null)
        private set
    var status: String by mutableStateOf("No MIDI destination is chosen.")
        private set
    var scoreAddress: String? by mutableStateOf(null)
        private set
    var notice: String? by mutableStateOf(null)
        private set

    fun update(snapshotJson: String) {
        val data = runCatching { Json.parseToJsonElement(snapshotJson).jsonObject }.getOrNull() ?: return
        destinations = data.options("destinations")
        selectedDestination = data.optionalString("selectedDestination")
        receivingSynths = data.options("receivingSynths")
        selectedReceivingSynth = data.optionalString("selectedReceivingSynth")
        routes = data.options("routes")
        selectedRoute = data.optionalString("selectedRoute")
        status = data.optionalString("status") ?: "No MIDI destination is chosen."
        notice = data.optionalString("notice")
        scoreAddress = data.optionalString("scoreAddress")
    }

    private fun JsonObject.options(name: String): List<JammerMenuOption> =
        (get(name) as? JsonArray)?.mapNotNull { element ->
            val value = element as? JsonObject ?: return@mapNotNull null
            val id = value.optionalString("id") ?: return@mapNotNull null
            val label = value.optionalString("label") ?: return@mapNotNull null
            JammerMenuOption(id, label)
        } ?: emptyList()

    private fun JsonObject.optionalString(name: String): String? =
        get(name)?.takeUnless { it == JsonNull }?.jsonPrimitive?.content
}

/** Implemented by the Swift Core MIDI adapter and invoked by the shared Compose menu. */
interface IosMidiMenuBridge {
    fun refresh()
    fun chooseDestination(id: String?)
    fun connectScore(address: String)
    fun chooseReceivingSynth(profileId: String)
    fun chooseRoute(receiver: String)
}
