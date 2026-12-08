// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.ActivityNotFoundException
import android.content.Intent
import android.provider.AlarmClock
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

@Composable
internal fun AndroidStagePlayScreen(
    finishing: Boolean,
    pinStage: Boolean,
    onPinStageChange: (Boolean) -> Unit,
    onHome: () -> Unit,
    onStart: () -> Unit,
) {
    val context = LocalContext.current
    val steps = if (finishing) listOf(
        StageStep("Do Not Disturb", "In Quick Settings, restore Do Not Disturb if you changed it for the performance."),
        StageStep("Alarms", "In Clock, turn back on any alarms you paused for the performance."),
        StageStep("Screen pinning", "If you enabled app pinning in Settings for the performance, return it to its previous setting."),
    ) else listOf(
        StageStep("Do Not Disturb", "In Settings, search for Do Not Disturb. Check which calls and notifications can get through, and leave media sound allowed so you can hear Jammer. Turn on Do Not Disturb when ready."),
        StageStep("Alarms", "In Clock, turn off any alarms due during your performance."),
        StageStep("Screen pinning", "To keep Jammer on screen, search Settings for App pinning or Screen pinning and turn it on. Then select Pin Jammer when I start and confirm the system prompt. Android may ask for your screen lock when you leave."),
    )
    JammerStagePlayScreen(finishing, steps, onHome, onStart) {
        OutlinedButton(onClick = {
            try {
                context.startActivity(Intent(AlarmClock.ACTION_SHOW_ALARMS))
            } catch (_: ActivityNotFoundException) {
                Toast.makeText(context, "Open Clock and choose Alarm.", Toast.LENGTH_LONG).show()
            }
        }) {
            Text("Open Clock alarms")
        }
        if (!finishing) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.heightIn(min = 48.dp)
                    .toggleable(pinStage, role = Role.Checkbox, onValueChange = onPinStageChange),
            ) {
                Checkbox(checked = pinStage, onCheckedChange = null)
                Text("Pin Jammer when I start", color = JammerPalette.Rosewood)
            }
        }
    }
}
