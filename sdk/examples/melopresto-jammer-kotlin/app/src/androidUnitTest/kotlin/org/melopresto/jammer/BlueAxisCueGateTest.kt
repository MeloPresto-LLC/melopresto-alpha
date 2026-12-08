// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class BlueAxisCueGateTest {
    private val ms = 1_000_000L

    @Test
    fun startsOnceWhenTheCueAppliesAndKeepsRunningWhileItHolds() {
        val gate = BlueAxisCueGate()
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 0))
        assertEquals(BlueAxisCueGate.Command.START, gate.onCue(true, 10 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(true, 20 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(true, 2_000 * ms))
    }

    @Test
    fun stopsOnlyAfterTheCueHasBeenAbsentForTheReleaseTime() {
        val gate = BlueAxisCueGate(releaseNanos = 80 * ms)
        assertEquals(BlueAxisCueGate.Command.START, gate.onCue(true, 0))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 30 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 79 * ms))
        assertEquals(BlueAxisCueGate.Command.STOP, gate.onCue(false, 80 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 500 * ms))
    }

    @Test
    fun aBriefDropoutAtTheEdgeOfALandingDoesNotRestartTheMotor() {
        val gate = BlueAxisCueGate(releaseNanos = 80 * ms)
        assertEquals(BlueAxisCueGate.Command.START, gate.onCue(true, 0))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 40 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(true, 60 * ms))
        assertEquals(BlueAxisCueGate.Command.NONE, gate.onCue(false, 120 * ms))
        assertEquals(BlueAxisCueGate.Command.STOP, gate.onCue(false, 140 * ms))
    }

    @Test
    fun startsAgainAfterAStop() {
        val gate = BlueAxisCueGate(releaseNanos = 80 * ms)
        gate.onCue(true, 0)
        assertEquals(BlueAxisCueGate.Command.STOP, gate.onCue(false, 100 * ms))
        assertEquals(BlueAxisCueGate.Command.START, gate.onCue(true, 200 * ms))
    }

    @Test
    fun resetReportsWhetherAVibrationWasRunning() {
        val gate = BlueAxisCueGate()
        assertFalse(gate.reset())
        gate.onCue(true, 0)
        assertTrue(gate.reset())
        assertFalse(gate.reset())
        assertEquals(BlueAxisCueGate.Command.START, gate.onCue(true, 10 * ms))
    }
}
