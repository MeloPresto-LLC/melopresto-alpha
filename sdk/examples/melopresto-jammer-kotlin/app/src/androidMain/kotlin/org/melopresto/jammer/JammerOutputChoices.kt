// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.material3.Button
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val ChoiceText = JammerPalette.Rosewood
private val ChoiceNotice = JammerPalette.Rosewood

/**
 * The two output choices on MeloPresto Jammer's menu, beside "Fit to your
 * hand": which synthesizer plays what the jammist plays on the button-field,
 * and, separately, one MIDI destination that is also sent it, with the
 * route supported by the receiver behind that destination. This draws
 * what [JammerOutputs] states and passes each tap on; it decides nothing.
 */
@Composable
internal fun JammerOutputChoices(outputs: JammerOutputs, onSynthScreen: () -> Unit) {
    val synth = outputs.synthState
    synth.setup?.let { plugin ->
        val samsungSleeping = outputs.samsungBatterySettings && plugin.availability == SynthAvailability.Sleeping
        AlertDialog(
            onDismissRequest = outputs::dismissSynthSetup,
            title = { Text("Enable ${plugin.displayName}") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    if (samsungSleeping) {
                        Text("Samsung lists this app as “${plugin.settingsAppName}”.")
                        Text(
                            buildAnnotatedString {
                                append("1. Tap Open Deep sleeping apps below.\n2. On that screen, tap ")
                                withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append("⋮") }
                                append(" (More options), then Remove.\n")
                                append("3. Select only “${plugin.settingsAppName}”, then tap Remove again.\n")
                                append("4. Press Back to return to Jammer.")
                            },
                            modifier = Modifier.padding(top = 12.dp),
                        )
                        Text("Remove takes the app off the sleeping list. It does not uninstall it.", modifier = Modifier.padding(top = 12.dp))
                    } else {
                        Text("In phone settings, enable “${plugin.settingsAppName}”, then return here. If the phone has put it to sleep, remove it from the sleeping-app list.")
                    }
                    Text("Jammer will select ${plugin.displayName} when you return and it is enabled. Other synths may stay asleep. Jammer releases the active synth when you leave.", modifier = Modifier.padding(top = 12.dp))
                    outputs.synthSettingsError?.let { Text(it, modifier = Modifier.padding(top = 8.dp)) }
                }
            },
            confirmButton = {
                TextButton(onClick = { outputs.openSynthSettings(battery = samsungSleeping) }) {
                    Text(if (samsungSleeping) "Open Deep sleeping apps" else "App settings")
                }
            },
            dismissButton = { TextButton(onClick = outputs::dismissSynthSetup) { Text("Cancel") } },
        )
    }
    Column(Modifier.fillMaxWidth().padding(top = 14.dp)) {
        OutputDropdown(
            label = "Synthesizer",
            options = synth.options,
            selected = synth.options.firstOrNull { it.identity == synth.chosen },
            optionLabel = { it.label },
            emptyLabel = synth.chosenName,
            onChoose = { outputs.chooseSynth(it.identity) },
        )
        // Offered only when the chosen synthesizer states a screen of its own.
        if (outputs.chosenSynthHasScreen) {
            Button(onClick = onSynthScreen, modifier = Modifier.padding(top = 4.dp)) {
                Text("Synthesizer screen")
            }
        }
        OutputDropdown(
            label = "Presets",
            options = synth.presetNames.indices.toList(),
            selected = synth.presetIndex.takeIf { it in synth.presetNames.indices },
            optionLabel = { synth.presetNames[it] },
            emptyLabel = when {
                synth.presetsLoading -> "Loading presets…"
                synth.presetNames.isEmpty() -> "No presets available here"
                else -> "Synthesizer default"
            },
            enabled = !synth.presetsLoading && synth.presetNames.isNotEmpty(),
            onChoose = { outputs.chooseSynth(synth.chosen, it) },
            modifier = Modifier.padding(top = 8.dp),
        )
        Text(synth.status, color = ChoiceText, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
        synth.notice?.let { Text(it, color = ChoiceNotice, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp)) }
        // Shown only while no synthesizer can sound: the one control that starts the chosen one again.
        if (synth.canRetry) {
            Button(onClick = outputs::retrySynth, modifier = Modifier.padding(top = 4.dp)) {
                Text("Retry")
            }
        }

        val midi = outputs.midiState
        OutputDropdown(
            label = "MIDI destination",
            options = midi.options,
            selected = midi.options.firstOrNull { it.identity == midi.chosen },
            optionLabel = { it.label },
            emptyLabel = "None",
            onChoose = { outputs.chooseMidiDestination(it.identity) },
            modifier = Modifier.padding(top = 14.dp),
        )
        if (midi.chosen != null) {
            if (midi.receivingSynths.size > 1) {
                OutputDropdown(
                    label = "Receiving synth",
                    options = midi.receivingSynths,
                    selected = midi.receivingSynths.firstOrNull { it.profileId == midi.receivingSynthSelected },
                    optionLabel = { it.label },
                    emptyLabel = "Choose a receiving synth",
                    onChoose = { outputs.chooseMidiReceivingSynth(it.profileId) },
                    modifier = Modifier.padding(top = 14.dp),
                )
            }
            OutputDropdown(
                label = "Route",
                options = midi.routes,
                selected = midi.routes.firstOrNull { it.receiver == midi.routeSelected },
                optionLabel = { it.label },
                emptyLabel = "Choose a route",
                enabled = midi.routes.isNotEmpty(),
                onChoose = { outputs.chooseMidiRoute(it.receiver) },
                modifier = Modifier.padding(top = 14.dp),
            )
        }
        Text(midi.status, color = ChoiceText, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
        midi.notice?.let { Text(it, color = ChoiceNotice, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp)) }
    }
}

/** One current choice, with a scrollable menu of the discovered destinations. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun <T> OutputDropdown(
    label: String,
    options: List<T>,
    selected: T?,
    optionLabel: (T) -> String,
    emptyLabel: String,
    onChoose: (T) -> Unit,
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
            value = selected?.let(optionLabel) ?: emptyLabel,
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
                    text = { Text(optionLabel(option)) },
                    onClick = {
                        requested = false
                        onChoose(option)
                    },
                )
            }
        }
    }
}
