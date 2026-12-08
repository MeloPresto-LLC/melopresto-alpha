// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.IntSize

/** Release builds intentionally contain no report of a button-field's rows. */
@Suppress("UNUSED_PARAMETER")
@Composable
internal fun DebugFieldRowReport(layoutKey: Any, pane: IntSize, centersY: () -> List<Float>, diameterPx: () -> Float?) = Unit
