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

/** Native discovery updates this Compose state; Rust remains the output route authority. */
class IosSynthMenuState {
    var synthesizers: List<JammerMenuOption> by mutableStateOf(emptyList())
        private set
    var selectedSynthesizer: String? by mutableStateOf(null)
        private set
    var status: String by mutableStateOf("Looking for MeloPresto instruments…")
        private set
    var notice: String? by mutableStateOf(null)
        private set
    var hasScreen: Boolean by mutableStateOf(false)
        private set

    var presets: List<JammerMenuOption> by mutableStateOf(emptyList())
        private set
    var selectedPreset: String? by mutableStateOf(null)
        private set

    var editorOpen: Boolean by mutableStateOf(false)
        private set

    fun setEditorVisible(visible: Boolean) { editorOpen = visible }

    fun update(snapshotJson: String) {
        val data = runCatching { Json.parseToJsonElement(snapshotJson).jsonObject }.getOrNull() ?: return
        synthesizers = (data["synthesizers"] as? JsonArray)?.mapNotNull { element ->
            val value = element as? JsonObject ?: return@mapNotNull null
            val id = value["id"]?.jsonPrimitive?.content ?: return@mapNotNull null
            val name = value["name"]?.jsonPrimitive?.content ?: return@mapNotNull null
            JammerMenuOption(id, name)
        } ?: emptyList()
        presets = (data["presets"] as? JsonArray)?.mapNotNull { element ->
            val value = element as? JsonObject ?: return@mapNotNull null
            val id = value["id"]?.jsonPrimitive?.content ?: return@mapNotNull null
            val name = value["name"]?.jsonPrimitive?.content ?: return@mapNotNull null
            JammerMenuOption(id, name)
        } ?: emptyList()
        selectedPreset = data["selectedPreset"]?.takeUnless { it == JsonNull }?.jsonPrimitive?.content
        selectedSynthesizer = data["selected"]?.takeUnless { it == JsonNull }?.jsonPrimitive?.content
        status = data["status"]?.jsonPrimitive?.content ?: "Looking for MeloPresto instruments…"
        notice = data["notice"]?.takeUnless { it == JsonNull }?.jsonPrimitive?.content
        hasScreen = data["hasScreen"]?.jsonPrimitive?.content == "true"
    }
}

interface IosSynthMenuBridge {
    fun choosePreset(id: String)
    fun chooseSynthesizer(id: String)
    fun openSynthesizerScreen()
    fun closeSynthesizerScreen()
}
