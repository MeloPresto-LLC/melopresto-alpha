// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class StageStep(val title: String, val instructions: String)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun JammerStagePlayScreen(
    finishing: Boolean,
    steps: List<StageStep>,
    onHome: () -> Unit,
    onStart: () -> Unit,
    deviceControls: (@Composable () -> Unit)? = null,
) {
    Column(
        Modifier.fillMaxSize()
            .background(JammerPalette.BrassBright)
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(if (finishing) "After Stage Play" else "Stage Play", color = JammerPalette.Rosewood, fontSize = 28.sp)
        for (step in steps) {
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(step.title, color = JammerPalette.Rosewood, fontSize = 18.sp)
                Text(step.instructions, color = JammerPalette.Rosewood)
            }
        }
        deviceControls?.invoke()
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!finishing) Button(onClick = onStart) { Text("Start Stage Play") }
            if (finishing) Button(onClick = onHome) { Text("Home") }
            else OutlinedButton(onClick = onHome) { Text("Cancel") }
        }
    }
}
