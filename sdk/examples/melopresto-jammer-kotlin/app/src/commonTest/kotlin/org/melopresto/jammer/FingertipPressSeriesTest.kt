// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class FingertipPressSeriesTest {
    @Test
    fun countsThreePressesDownAndAveragesThem() {
        val series = FingertipPressSeries()
        assertEquals(3, series.remaining)
        assertNull(series.add(16.9))
        assertEquals(2, series.remaining)
        assertNull(series.add(14.5))
        assertEquals(1, series.remaining)
        val average = series.add(15.7)
        assertEquals(0, series.remaining)
        assertEquals(15.7, average!!, 1e-9)
        assertEquals(listOf(16.9, 14.5, 15.7), series.widths)
    }

    @Test
    fun aPressAfterTheLastDoesNotChangeTheAverage() {
        val series = FingertipPressSeries()
        series.add(16.0)
        series.add(17.0)
        val average = series.add(18.0)
        assertEquals(17.0, average!!, 1e-9)
        assertEquals(17.0, series.add(30.0)!!, 1e-9)
        assertEquals(3, series.widths.size)
    }

    @Test
    fun theCountCanBeSet() {
        val series = FingertipPressSeries(pressCount = 1)
        assertEquals(12.5, series.add(12.5)!!, 1e-9)
    }
}
