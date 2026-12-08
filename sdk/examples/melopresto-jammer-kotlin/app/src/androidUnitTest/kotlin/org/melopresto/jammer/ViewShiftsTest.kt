// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals

class ViewShiftsTest {
    @Test
    fun theFiveShiftsMoveOneNoteClassOneOctaveOrBackToRe0() {
        val shifts = viewShifts(ViewAnchor(nGen = 3, octave = -1))
        assertEquals(
            listOf(
                "← Notes" to ViewAnchor(2, -1),
                "↓ Register" to ViewAnchor(3, -2),
                "Re0" to ViewAnchor(0, 0),
                "↑ Register" to ViewAnchor(3, 0),
                "Notes →" to ViewAnchor(4, -1),
            ),
            shifts,
        )
    }
}
