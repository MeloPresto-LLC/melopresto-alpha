// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize

/**
 * Whether [position] lies on the button-field's own pane of [size]. A finger
 * that started on the button-field stays with it when it slides off, so a
 * position outside the pane (above it, on a synthesizer's screen, for one)
 * plays no note-button and releases the one it held.
 */
internal fun fieldContains(size: IntSize, position: Offset): Boolean =
    position.x >= 0f && position.y >= 0f && position.x < size.width && position.y < size.height
