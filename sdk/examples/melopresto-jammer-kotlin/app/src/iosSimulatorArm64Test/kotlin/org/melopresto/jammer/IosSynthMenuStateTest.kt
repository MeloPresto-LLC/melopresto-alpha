// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class IosSynthMenuStateTest {
    @Test
    fun factoryPresetNumbersAndNamesSurviveTheNativeMenuSnapshot() {
        val state = IosSynthMenuState()
        state.update("""{"presets":[{"id":"7","name":"Warm singer"},{"id":"42","name":"Bright singer"}],"selectedPreset":"42"}""")
        assertEquals(listOf(JammerMenuOption("7", "Warm singer"), JammerMenuOption("42", "Bright singer")), state.presets)
        assertEquals("42", state.selectedPreset)
        state.update("""{"presets":[],"selectedPreset":null}""")
        assertTrue(state.presets.isEmpty())
        assertNull(state.selectedPreset)
    }
}
