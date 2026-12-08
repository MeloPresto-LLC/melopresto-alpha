// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals

class FieldTouchInputTest {
    @Test fun tracksIndependentFingersAndRejectsStaleMovesAfterFieldReplacement() {
        val input = JammerFieldInput()
        val events = mutableListOf<String>()
        val handler = { id: Long, x: Double, y: Double, pressed: Boolean ->
            events += "$id $x $y $pressed"
        }
        input.bindTouches(handler)
        input.beginTouch(1, .1, .2)
        input.beginTouch(2, .3, .4)
        input.moveTouch(1, .6, .7)
        input.endTouch(2)
        input.endTouch(2)
        input.bindTouches(null)
        input.bindTouches(handler)
        input.moveTouch(1, .8, .9)
        input.endTouch(1)
        input.setSceneActive(false)
        input.beginTouch(1, .1, .2)
        input.setSceneActive(true)
        input.moveTouch(1, .5, .5)
        input.beginTouch(1, .3, .4)
        input.endTouch(1)
        assertEquals(listOf("1 0.1 0.2 true", "2 0.3 0.4 true", "1 0.6 0.7 true",
            "2 0.0 0.0 false", "1 0.3 0.4 true", "1 0.0 0.0 false"), events)
    }
}
