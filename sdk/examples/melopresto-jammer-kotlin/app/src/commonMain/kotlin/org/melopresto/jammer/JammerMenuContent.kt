// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt

/** One platform-discovered choice. Musical policy is decided by Rust. */
data class JammerMenuOption(val id: String, val label: String)

/** Score's native Network MIDI 2.0 listener defaults to port 5504. */
internal fun scoreNetworkAddress(input: String): String {
    val host = input.trim()
    return when {
        host.isEmpty() -> ""
        host.startsWith("[") && host.endsWith("]") -> "$host:5504"
        host.startsWith("[") -> host
        host.count { it == ':' } > 1 -> "[$host]:5504"
        ':' !in host -> "$host:5504"
        else -> host
    }
}

/** Display state for the menu shared by Android and iOS. */
data class JammerMenuState(
    val fingerWidthMm: Double,
    val mirrored: Boolean,
    val synthesizers: List<JammerMenuOption> = emptyList(),
    val selectedSynthesizer: String? = null,
    val synthesizerStatus: String = "",
    val synthesizerNotice: String? = null,
    val synthesizerHasScreen: Boolean = false,
    val presets: List<JammerMenuOption> = emptyList(),
    val selectedPreset: String? = null,
    val presetsLoading: Boolean = false,
    val midiDestinations: List<JammerMenuOption> = emptyList(),
    val selectedMidiDestination: String? = null,
    val receivingSynths: List<JammerMenuOption> = emptyList(),
    val selectedReceivingSynth: String? = null,
    val midiRoutes: List<JammerMenuOption> = emptyList(),
    val selectedMidiRoute: String? = null,
    val midiStatus: String = "No MIDI destination is chosen.",
    val midiNotice: String? = null,
    val scoreAddress: String? = null,
)

/** Actions stay with the platform launcher and its audio/MIDI adapters. */
data class JammerMenuActions(
    val play: () -> Unit,
    val stagePlay: () -> Unit,
    val exit: () -> Unit,
    val fitHand: () -> Unit,
    val mirror: (Boolean) -> Unit,
    val chooseSynthesizer: (String) -> Unit,
    val choosePreset: (String) -> Unit,
    val openSynthesizerScreen: () -> Unit,
    val chooseMidiDestination: (String?) -> Unit,
    val chooseReceivingSynth: (String) -> Unit,
    val chooseMidiRoute: (String) -> Unit,
    val connectScore: (String) -> Unit = {},
)

/** The Android menu's controls, driven by each platform's discovered outputs. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun JammerMenuContent(
    state: JammerMenuState,
    actions: JammerMenuActions,
    calibrationContent: (@Composable () -> Unit)? = null,
    outputContent: (@Composable () -> Unit)? = null,
) {
    Column(
        Modifier.fillMaxSize()
            .background(JammerPalette.BrassBright)
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
    ) {
        Text("MeloPresto™ Jammer", color = JammerPalette.Rosewood, fontSize = 28.sp)
        FlowRow(
            modifier = Modifier.fillMaxWidth().padding(top = 18.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Button(onClick = actions.play) { Text("Play") }
            Button(onClick = actions.stagePlay) { Text("Stage Play") }
            Button(onClick = actions.exit) { Text("Exit") }
        }
        val fingerWidth = (state.fingerWidthMm * 10.0).roundToInt() / 10.0
        Button(onClick = actions.fitHand, modifier = Modifier.padding(top = 12.dp)) {
            Text("Fit to your hand (finger $fingerWidth mm)")
        }
        calibrationContent?.invoke()
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.padding(top = 4.dp),
        ) {
            Checkbox(checked = state.mirrored, onCheckedChange = actions.mirror)
            Text("Mirror the button field", color = JammerPalette.Rosewood)
        }
        if (outputContent != null) {
            outputContent()
        } else Column(Modifier.fillMaxWidth().padding(top = 14.dp)) {
            MenuChoice(
                label = "Synthesizer",
                options = state.synthesizers,
                selectedId = state.selectedSynthesizer,
                emptyLabel = "None",
                onChoose = actions.chooseSynthesizer,
            )
            if (state.synthesizerHasScreen) {
                Button(onClick = actions.openSynthesizerScreen, modifier = Modifier.padding(top = 4.dp)) {
                    Text("Synthesizer screen")
                }
            }
            MenuChoice(
                label = "Presets",
                options = state.presets,
                selectedId = state.selectedPreset,
                emptyLabel = if (state.presetsLoading) "Loading presets…" else if (state.presets.isEmpty()) "No presets available here" else "Synthesizer default",
                enabled = !state.presetsLoading && state.presets.isNotEmpty(),
                onChoose = actions.choosePreset,
                modifier = Modifier.padding(top = 8.dp),
            )
            if (state.synthesizerStatus.isNotEmpty()) {
                Text(state.synthesizerStatus, color = JammerPalette.Rosewood, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
            }
            state.synthesizerNotice?.let {
                Text(it, color = JammerPalette.Rosewood, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
            }
            MenuChoice(
                label = "MIDI destination",
                options = listOf(JammerMenuOption("", "None")) + state.midiDestinations,
                selectedId = state.selectedMidiDestination ?: "",
                emptyLabel = "None",
                onChoose = { actions.chooseMidiDestination(it.ifEmpty { null }) },
                modifier = Modifier.padding(top = 14.dp),
            )
            if (state.scoreAddress != null) {
                var address by remember(state.scoreAddress) { mutableStateOf(state.scoreAddress) }
                val focus = LocalFocusManager.current
                OutlinedTextField(
                    value = address,
                    onValueChange = { address = it },
                    label = { Text("Mac running MeloPresto Score") },
                    supportingText = { Text("Enter the Mac’s local hostname or IP address.") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("score.address"),
                )
                Button(
                    onClick = {
                        focus.clearFocus()
                        actions.connectScore(scoreNetworkAddress(address))
                    },
                    enabled = address.isNotBlank(),
                    modifier = Modifier.padding(top = 4.dp).testTag("score.connect"),
                ) { Text("Connect to Score") }
                Text(
                    "With the original Play tuning, connecting sets the Jammer’s reference pitch to the Score staff’s D4.",
                    color = JammerPalette.Rosewood,
                    fontSize = 14.sp,
                    modifier = Modifier.padding(top = 4.dp),
                )
            } else if (state.selectedMidiDestination != null) {
                if (state.receivingSynths.size > 1) {
                    MenuChoice(
                        label = "Receiving synth",
                        options = state.receivingSynths,
                        selectedId = state.selectedReceivingSynth,
                        emptyLabel = "Choose a receiving synth",
                        onChoose = actions.chooseReceivingSynth,
                        modifier = Modifier.padding(top = 14.dp),
                    )
                }
                MenuChoice(
                    label = "Route",
                    options = state.midiRoutes,
                    selectedId = state.selectedMidiRoute,
                    emptyLabel = "Choose a route",
                    enabled = state.midiRoutes.isNotEmpty(),
                    onChoose = actions.chooseMidiRoute,
                    modifier = Modifier.padding(top = 14.dp),
                )
            }
            Text(state.midiStatus, color = JammerPalette.Rosewood, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp).testTag("midi.status"))
            state.midiNotice?.let {
                Text(it, color = JammerPalette.Rosewood, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MenuChoice(
    label: String,
    options: List<JammerMenuOption>,
    selectedId: String?,
    emptyLabel: String,
    onChoose: (String) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    var requested by remember(options, enabled) { mutableStateOf(false) }
    val expanded = requested && enabled && options.isNotEmpty()
    ExposedDropdownMenuBox(
        expanded = expanded,
        onExpandedChange = { requested = it && enabled && options.isNotEmpty() },
        modifier = modifier.fillMaxWidth(),
    ) {
        OutlinedTextField(
            value = options.firstOrNull { it.id == selectedId }?.label ?: emptyLabel,
            onValueChange = {},
            readOnly = true,
            enabled = enabled,
            label = { Text(label) },
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = JammerPalette.Rosewood,
                unfocusedBorderColor = JammerPalette.Rosewood,
                disabledBorderColor = JammerPalette.Rosewood,
                disabledTextColor = JammerPalette.Rosewood.copy(alpha = 0.65f),
                disabledLabelColor = JammerPalette.Rosewood.copy(alpha = 0.65f),
            ),
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded) },
            modifier = Modifier.menuAnchor().fillMaxWidth(),
        )
        ExposedDropdownMenu(
            expanded = expanded,
            onDismissRequest = { requested = false },
            modifier = Modifier.heightIn(max = 320.dp),
        ) {
            options.forEach { option ->
                DropdownMenuItem(
                    text = { Text(option.label) },
                    onClick = {
                        requested = false
                        onChoose(option.id)
                    },
                )
            }
        }
    }
}
