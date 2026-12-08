// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class TwoFingertipPressTest {
    private val ms = 1_000_000L
    private fun p(x: Float, y: Float = 100f) = TwoFingertipPress.Point(x, y)
    private fun pair(separation: Float) = listOf(p(200f), p(200f + separation))

    @Test
    fun fingertipWidthIsTheDistanceBetweenTwoFingertipsHeldTogether() {
        // Two touches 280 px apart on a 420 dpi screen, at any place and angle.
        val pxPerMm = 420.0 / 25.4
        val expected = 280.0 / pxPerMm
        for ((a, b) in listOf(
            p(400f, 900f) to p(680f, 900f),
            p(680f, 900f) to p(400f, 900f),
            p(100f, 100f) to p(100f + 168f, 100f + 224f),
        )) {
            assertEquals(expected, assertNotNull(fingertipWidthMm(a, b, pxPerMm)), 1e-4)
        }
    }

    @Test
    fun aDistanceThatIsNotAFingertipWidthGivesNoMeasurement() {
        // At 10 px per millimetre the pixel distances below are exact millimetres.
        fun apart(mm: Float) = fingertipWidthMm(p(0f, 0f), p(mm * 10f, 0f), 10.0)
        assertEquals(8.0, UniversalDefaults.fingertipWidthMinMm)
        assertEquals(30.0, UniversalDefaults.fingertipWidthMaxMm)
        assertNull(apart(7.9f))
        assertNotNull(apart(8.0f))
        assertNotNull(apart(30.0f))
        assertNull(apart(30.1f))
        // Fingers far apart, one touch reported twice, and an unusable screen scale.
        assertNull(fingertipWidthMm(p(100f, 900f), p(900f, 900f), 420.0 / 25.4))
        assertNull(fingertipWidthMm(p(400f, 900f), p(400f, 900f), 420.0 / 25.4))
        assertNull(fingertipWidthMm(p(0f, 0f), p(280f, 0f), 0.0))
        assertNull(fingertipWidthMm(p(0f, 0f), p(Float.NaN, 0f), 420.0 / 25.4))
    }

    @Test
    fun twoTouchesHeldLongEnoughAreMeasured() {
        val press = TwoFingertipPress()
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 0))
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 200 * ms))
        val state = press.onTouches(pair(280f), 400 * ms)
        assertIs<TwoFingertipPress.State.Measured>(state)
        assertEquals(280f, state.b.x - state.a.x)
    }

    @Test
    fun stillFingersAreMeasuredByTheTickWithoutFurtherTouchEvents() {
        val press = TwoFingertipPress()
        press.onTouches(pair(280f), 0)
        assertEquals(TwoFingertipPress.State.Holding, press.onTick(399 * ms))
        assertIs<TwoFingertipPress.State.Measured>(press.onTick(400 * ms))
    }

    @Test
    fun aQuickTwoFingerTapIsMeasuredWhenAFingerLifts() {
        val press = TwoFingertipPress()
        press.onTouches(pair(280f), 0)
        press.onTouches(pair(280f), 100 * ms)
        assertIs<TwoFingertipPress.State.Measured>(press.onTouches(listOf(p(200f)), 160 * ms))
    }

    @Test
    fun aPressAbandonedAtOnceIsNotMeasured() {
        val press = TwoFingertipPress()
        press.onTouches(pair(280f), 0)
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(listOf(p(200f)), 50 * ms))
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(emptyList(), 60 * ms))
        // A fresh press starts its own timing.
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 1_000 * ms))
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 1_300 * ms))
        assertIs<TwoFingertipPress.State.Measured>(press.onTouches(pair(280f), 1_400 * ms))
    }

    @Test
    fun oneTouchIsReportedOnlyOnceItHasLasted() {
        val press = TwoFingertipPress()
        // The first finger of a two-finger press lands a moment early: nothing to report.
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(listOf(p(200f)), 0))
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 30 * ms))
        press.reset()
        press.onTouches(emptyList(), 40 * ms)
        // One finger alone, held.
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(listOf(p(200f)), 1_000 * ms))
        assertEquals(TwoFingertipPress.State.Waiting, press.onTick(1_399 * ms))
        assertEquals(TwoFingertipPress.State.OneTouch, press.onTick(1_400 * ms))
        assertEquals(TwoFingertipPress.State.OneTouch, press.onTouches(listOf(p(201f)), 1_500 * ms))
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(emptyList(), 1_600 * ms))
    }

    @Test
    fun threeTouchesAreReportedAndNotMeasured() {
        val press = TwoFingertipPress()
        assertEquals(
            TwoFingertipPress.State.TooManyTouches,
            press.onTouches(listOf(p(200f), p(480f), p(700f)), 0),
        )
        assertEquals(TwoFingertipPress.State.Waiting, press.onTick(5_000 * ms))
    }

    @Test
    fun afterARejectedPressNothingIsReportedUntilEveryFingerHasLifted() {
        val press = TwoFingertipPress()
        press.onTouches(pair(700f), 0)
        assertIs<TwoFingertipPress.State.Measured>(press.onTick(400 * ms))
        // The caller found the pair unusable (fingers apart) and discards it.
        press.reset()
        assertEquals(TwoFingertipPress.State.Waiting, press.onTick(900 * ms))
        // The fingers lift one after the other; neither step is a new report.
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(listOf(p(200f)), 1_000 * ms))
        assertEquals(TwoFingertipPress.State.Waiting, press.onTick(2_000 * ms))
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(emptyList(), 2_100 * ms))
        // The next press is timed afresh.
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 3_000 * ms))
        assertIs<TwoFingertipPress.State.Measured>(press.onTick(3_400 * ms))
    }

    @Test
    fun theMedianSeparationOfTheFinalSamplesIsUsed() {
        val press = TwoFingertipPress()
        // The fingers settle: early samples are wide, one late sample is a stray.
        press.onTouches(pair(330f), 0)
        press.onTouches(pair(310f), 100 * ms)
        press.onTouches(pair(281f), 200 * ms)
        press.onTouches(pair(280f), 260 * ms)
        press.onTouches(pair(240f), 320 * ms)
        press.onTouches(pair(279f), 380 * ms)
        val state = press.onTouches(pair(280f), 400 * ms)
        assertIs<TwoFingertipPress.State.Measured>(state)
        assertEquals(280f, state.b.x - state.a.x)
    }

    @Test
    fun aMeasuredPressStaysMeasuredUntilReset() {
        val press = TwoFingertipPress()
        press.onTouches(pair(280f), 0)
        val first = press.onTouches(pair(280f), 400 * ms)
        assertEquals(first, press.onTouches(emptyList(), 500 * ms))
        assertEquals(first, press.onTick(900 * ms))
        press.reset()
        assertEquals(TwoFingertipPress.State.Waiting, press.onTouches(emptyList(), 1_000 * ms))
        assertEquals(TwoFingertipPress.State.Holding, press.onTouches(pair(280f), 1_100 * ms))
    }
}
