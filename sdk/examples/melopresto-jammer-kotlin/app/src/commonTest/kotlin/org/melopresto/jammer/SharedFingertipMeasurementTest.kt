// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class SharedFingertipMeasurementTest {
    @Test
    fun theSameThreePressGestureAndBoundsWorkOnBothPlatforms() {
        val press = TwoFingertipPress()
        val series = FingertipPressSeries()
        val separations = listOf(160f, 170f, 180f)
        val widths = separations.mapIndexed { index, separation ->
            val start = index * 1_000_000_000L
            val touches = listOf(TwoFingertipPress.Point(0f, 0f), TwoFingertipPress.Point(separation, 0f))
            press.onTouches(touches, start)
            val measured = press.onTouches(touches, start + 400_000_000L) as TwoFingertipPress.State.Measured
            val width = fingertipWidthMm(measured.a, measured.b, 10.0, 8.0, 30.0)!!
            press.reset()
            press.onTouches(emptyList(), start + 500_000_000L)
            width
        }
        assertEquals(null, series.add(widths[0]))
        assertEquals(null, series.add(widths[1]))
        assertEquals(17.0, series.add(widths[2])!!, 1e-9)
        assertNull(fingertipWidthMm(TwoFingertipPress.Point(0f, 0f), TwoFingertipPress.Point(310f, 0f), 10.0, 8.0, 30.0))
    }
}
