// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.unit.IntSize
import kotlin.math.roundToInt

/**
 * A debug build states, for each layout of a button-field, how many rows of
 * note-buttons the Kernel's layout puts whole on the pane, so that the
 * emulator checks read the row-pairs from the built app (log tag
 * `JammerField`). [centersY] gives each note-button's centre height and
 * [diameterPx] the note-buttons' diameter, both from the Kernel's layout. A
 * release build has no such report.
 */
@Composable
internal fun DebugFieldRowReport(layoutKey: Any, pane: IntSize, centersY: () -> List<Float>, diameterPx: () -> Float?) {
    LaunchedEffect(layoutKey) {
        val diameter = diameterPx() ?: return@LaunchedEffect
        val rows = centersY().filter { it - diameter / 2 >= 0f && it + diameter / 2 <= pane.height }.map { it.roundToInt() }.distinct().size
        Log.i("JammerField", "pane ${pane.width}x${pane.height} whole rows $rows button ${diameter.roundToInt()} px")
    }
}
