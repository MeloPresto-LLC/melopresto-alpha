// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class JammerMotionSampleHolderTest {
    @Test
    fun updateCopiesLatestQuaternionWithoutKeepingCallerArray() {
        val holder = JammerMotionSampleHolder()
        val quaternion = floatArrayOf(0.5f, 0.1f, 0.2f, 0.3f)

        holder.updateQuaternion(timestampNs = 42L, quaternion = quaternion, screenQuarterTurns = 1)
        quaternion[0] = 0.0f

        assertTrue(holder.valid)
        assertEquals(42L, holder.timestampNs)
        assertEquals(0.5f, holder.qw)
        assertEquals(0.1f, holder.qx)
        assertEquals(0.2f, holder.qy)
        assertEquals(0.3f, holder.qz)
        assertEquals(1, holder.screenQuarterTurns)
    }

    @Test
    fun invalidateClearsStaleSample() {
        val holder = JammerMotionSampleHolder()
        holder.updateQuaternion(timestampNs = 42L, quaternion = floatArrayOf(1.0f, 0.0f, 0.0f, 0.0f))

        holder.invalidate()

        assertFalse(holder.valid)
        assertEquals(0L, holder.timestampNs)
        assertEquals(0, holder.screenQuarterTurns)
    }

    @Test
    fun nonFiniteQuaternionIsInvalidRatherThanForwarded() {
        val holder = JammerMotionSampleHolder()

        holder.updateQuaternion(timestampNs = 42L, quaternion = floatArrayOf(Float.NaN, 0.0f, 0.0f, 0.0f))

        assertFalse(holder.valid)
        assertEquals(0L, holder.timestampNs)
    }

    @Test
    fun invalidScreenQuarterTurnsAreInvalidRatherThanForwarded() {
        val holder = JammerMotionSampleHolder()

        holder.updateQuaternion(
            timestampNs = 42L,
            quaternion = floatArrayOf(1.0f, 0.0f, 0.0f, 0.0f),
            screenQuarterTurns = 4,
        )

        assertFalse(holder.valid)
        assertEquals(0, holder.screenQuarterTurns)
    }
}
