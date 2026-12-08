// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.melopresto.jammer.lesson.AppMode
import org.melopresto.jammer.lesson.JammerNavigation

class SynthScreenTest {
    private class Screen : AutoCloseable {
        var closes = 0
        override fun close() { closes += 1 }
    }

    private val surge = SynthScreenAddress(generation = 3, packageName = "p", pluginId = "id", instanceId = 1)

    @Test
    fun theScreenShownBelongsToTheInstanceThatSounds() {
        val link = SynthScreenLink()
        link.started(surge)
        val screen = Screen()
        assertTrue(link.show(screen, surge))
        assertEquals(0, screen.closes)
        // A screen asked for an instance that no longer sounds is closed at once.
        val stale = Screen()
        assertFalse(link.show(stale, surge.copy(instanceId = 0)))
        assertEquals(1, stale.closes)
        assertEquals(0, screen.closes)
    }

    @Test
    fun anyNewChoiceClosesTheScreenBeforeTheInstanceGoes() {
        val link = SynthScreenLink()
        link.started(surge)
        val screen = Screen()
        link.show(screen, surge)
        link.chooserChanged(generation = 3) // a change that keeps the instance: a notice, a focus change
        assertEquals(0, screen.closes)
        assertEquals(surge, link.address)
        link.chooserChanged(generation = 4) // a fall-back, a stop: the instance is gone
        assertEquals(1, screen.closes)
        assertNull(link.address)
    }

    @Test
    fun leavingClosesOnceAndForgetsTheAddress() {
        val link = SynthScreenLink()
        link.started(surge)
        val screen = Screen()
        link.show(screen, surge)
        link.leave()
        link.leave()
        link.hidden(screen)
        assertEquals(1, screen.closes)
        assertNull(link.address)
        // A new instance starts with no screen until the page asks for one.
        val next = surge.copy(generation = 5, instanceId = 2)
        link.started(next)
        assertEquals(next, link.address)
    }

    @Test
    fun thePageHidingItsScreenDoesNotCloseALaterOne() {
        val link = SynthScreenLink()
        link.started(surge)
        val first = Screen()
        val second = Screen()
        link.show(first, surge)
        link.show(second, surge)
        assertEquals(1, first.closes)
        link.hidden(first)
        link.leave()
        assertEquals(1, second.closes)
    }

    @Test
    fun aClosedScreenIsReportedOnlyWhenOneWasShownAndAfterItCloses() {
        val log = mutableListOf<String>()
        val link = SynthScreenLink(closedScreen = { log += "reported $it" })
        link.started(surge)
        link.leave()
        assertEquals(emptyList(), log, "no screen was ever shown, so none is reported closed")
        link.started(surge)
        val screen = object : AutoCloseable { override fun close() { log += "closed" } }
        link.show(screen, surge)
        link.chooserChanged(generation = 4)
        assertEquals(listOf("closed", "reported 1"), log)
        // The page closing its own screen is reported the same way, once.
        log.clear()
        link.started(surge)
        link.show(screen, surge)
        link.hidden(screen)
        link.leave()
        assertEquals(listOf("closed", "reported 1"), log)
    }

    @Test
    fun aFailedScreenStaysFailedAndIsClosedAtOnce() {
        var closes = 0
        val status = SynthScreenStatus(close = { closes += 1 })
        assertEquals(SynthScreenStatus.State.Asking, status.state)
        status.fail("too large")
        assertEquals(1, closes, "closed in the same turn as it fails")
        // A connect reply in the same turn of the main loop must not show the screen again.
        status.shown()
        status.asking()
        status.fail("again")
        assertEquals(SynthScreenStatus.State.Failed("too large"), status.state)
        assertEquals(1, closes)
        val shown = SynthScreenStatus(close = {}).apply { shown() }
        assertEquals(SynthScreenStatus.State.Shown, shown.state)
        shown.lost()
        assertEquals(SynthScreenStatus.State.Lost, shown.state)
        shown.shown()
        assertEquals(SynthScreenStatus.State.Lost, shown.state, "a lost screen stays lost too")
    }

    @Test
    fun aNarrowWindowGivesTheButtonFieldAStripAndAWideOneHalf() {
        // An upright phone: narrow.
        assertTrue(SynthScreenSplit.isNarrow(1080, 2424))
        assertEquals(606, SynthScreenSplit.fieldHeightPx(1080, 2424))
        // An unfolded phone, upright and turned, and an upright tablet of 4:3: wide or near-square.
        assertFalse(SynthScreenSplit.isNarrow(2076, 2152))
        assertEquals(1076, SynthScreenSplit.fieldHeightPx(2076, 2152))
        assertEquals(1038, SynthScreenSplit.fieldHeightPx(2152, 2076))
        assertFalse(SynthScreenSplit.isNarrow(1536, 2048))
        assertEquals(0, SynthScreenSplit.fieldHeightPx(0, 2048))
    }

    @Test
    fun theScreenTakesTheHeightItNeedsAndTheButtonFieldTakesTheRest() {
        // A folded phone held upright, 1080 by 2424, with Dexed (2111 by 1643) under a heading of 137:
        // fitted to 1080 it needs 841 (840.6 rounded up), so the button-field takes the other 1446 and no band is left.
        val needs = 137 + SynthScreenSplit.fittedHeightPx(1080, 2111, 1643)
        assertEquals(841, SynthScreenSplit.fittedHeightPx(1080, 2111, 1643))
        assertEquals(2424 - needs, SynthScreenSplit.fieldHeightPx(1080, 2424, needs))
        // A screen taller than the window allows leaves the button-field its smallest share, and is scrolled.
        assertEquals(606, SynthScreenSplit.fieldHeightPx(1080, 2424, screenNeedsPx = 2400))
        // The same rule on a wide window: a short screen gives the button-field the rest, a tall one leaves it half.
        assertEquals(2152 - 900, SynthScreenSplit.fieldHeightPx(2076, 2152, screenNeedsPx = 900))
        assertEquals(1076, SynthScreenSplit.fieldHeightPx(2076, 2152, screenNeedsPx = 1500))
        assertEquals(1076, SynthScreenSplit.fieldHeightPx(2076, 2152, screenNeedsPx = null))
    }

    @Test
    fun aScreenFittedToItsPanelNeverReachesPastItsLowerEdge() {
        // Surge XT on a folded phone held upright: 2225 by 1387 fitted to 1080 is 673.25 pixels tall.
        val needs = SynthScreenSplit.fittedHeightPx(1080, 2225, 1387)
        assertEquals(674, needs)
        for (panelHeight in listOf(673, 674)) {
            val view = SynthScreenViewport(panelWidth = 1080, panelHeight = panelHeight, contentWidth = 2225, contentHeight = 1387)
            assertTrue(view.contentViewportHeight * view.scale <= panelHeight + 1e-3f, "panel $panelHeight")
        }
    }

    @Test
    fun aVeryTallScreenDoesNotOverflowTheArithmetic() {
        // 1,100,000 by 2076 is more than a 32-bit integer holds.
        val view = SynthScreenViewport(panelWidth = 2076, panelHeight = 1000, contentWidth = 1, contentHeight = 1_100_000)
        assertTrue(view.shownHeight > 0)
        assertEquals(1000, view.viewportHeight)
        assertTrue(SynthScreenSplit.fittedHeightPx(2076, 1, 1_100_000) > 0)
    }

    @Test
    fun aScreenLargerThanCanBeShownIsRefused() {
        assertTrue(SynthScreenLimit.admits(2925, 2252))
        assertTrue(SynthScreenLimit.admits(SynthScreenLimit.MaxSidePx, 1024))
        assertTrue(SynthScreenLimit.admits(SynthScreenLimit.MaxSidePx, SynthScreenLimit.MaxSidePx))
        assertFalse(SynthScreenLimit.admits(SynthScreenLimit.MaxSidePx + 1, 100))
        assertFalse(SynthScreenLimit.admits(100, 1_000_000))
        assertFalse(SynthScreenLimit.admits(0, 100))
    }

    @Test
    fun aFingerOutsideTheButtonFieldPlaysNothing() {
        val pane = androidx.compose.ui.unit.IntSize(1080, 606)
        assertTrue(fieldContains(pane, androidx.compose.ui.geometry.Offset(10f, 0f)))
        assertTrue(fieldContains(pane, androidx.compose.ui.geometry.Offset(1079.5f, 605.5f)))
        assertFalse(fieldContains(pane, androidx.compose.ui.geometry.Offset(10f, -1f)), "above the button-field: on the synthesizer's screen")
        assertFalse(fieldContains(pane, androidx.compose.ui.geometry.Offset(1080f, 10f)))
        assertFalse(fieldContains(pane, androidx.compose.ui.geometry.Offset(10f, 606f)))
    }

    @Test
    fun theScaleIsReadFromTheDisplayTheWindowIsOn() {
        // Two displays of different density: the same fingertip width needs different pixels on each.
        assertEquals(390.0 / 25.4, InstrumentCalibration.reportedPxPerMm(xdpi = 390f, density = 2.4375f), 1e-9)
        assertEquals(480.0 / 25.4, InstrumentCalibration.reportedPxPerMm(xdpi = 480f, density = 3f), 1e-9)
        // A display that reports no physical density falls back to its logical density.
        assertEquals(2.0 * 160.0 / 25.4, InstrumentCalibration.reportedPxPerMm(xdpi = 0f, density = 2f), 1e-9)
    }

    @Test
    fun theScreenStartsFittedToThePanelWidth() {
        val view = SynthScreenViewport(panelWidth = 2076, panelHeight = 815, contentWidth = 2925, contentHeight = 2252)
        assertTrue(abs(view.scale - 2076f / 2925f) < 1e-6f)
        assertEquals(2076, view.shownWidth)
        assertEquals(2076, view.viewportWidth)
        assertEquals(815, view.viewportHeight)
        // What the plug-in app is told is in its own pixels and never more than its screen.
        assertEquals(2925, view.contentViewportWidth)
        assertEquals(1148, view.contentViewportHeight)
        // Scaled back to the panel, the part shown never reaches past it.
        assertTrue(view.contentViewportHeight * view.scale <= view.panelHeight)
        assertTrue(view.contentViewportWidth * view.scale <= view.panelWidth + 1e-3f)
        assertEquals(0, view.contentScrollY)
    }

    @Test
    fun aScreenShorterThanThePanelIsShownWhole() {
        val view = SynthScreenViewport(panelWidth = 2076, panelHeight = 1500, contentWidth = 2225, contentHeight = 1387)
        assertEquals(1294, view.shownHeight)
        assertEquals(1294, view.viewportHeight)
        assertEquals(1387, view.contentViewportHeight)
    }

    @Test
    fun pinchingEnlargesAboutTheFingersAndStaysWithinTheScreen() {
        val fitted = SynthScreenViewport(panelWidth = 1000, panelHeight = 500, contentWidth = 2000, contentHeight = 1000)
        val enlarged = fitted.transformed(factor = 2f, focusX = 500f, focusY = 250f, panX = 0f, panY = 0f)
        assertEquals(2f, enlarged.zoom)
        // The point under the fingers stays under them.
        assertEquals(500f, enlarged.scrollX)
        assertEquals(250f, enlarged.scrollY)
        // Never smaller than fitted, never larger than MaxZoom, never moved past an edge.
        assertEquals(1f, fitted.transformed(0.25f, 0f, 0f, 0f, 0f).zoom)
        assertEquals(SynthScreenViewport.MaxZoom, fitted.transformed(100f, 0f, 0f, 0f, 0f).zoom)
        val dragged = enlarged.transformed(1f, 0f, 0f, panX = -5000f, panY = -5000f)
        assertEquals((dragged.shownWidth - dragged.viewportWidth).toFloat(), dragged.scrollX)
        assertEquals((dragged.shownHeight - dragged.viewportHeight).toFloat(), dragged.scrollY)
        assertEquals(dragged.contentWidth - dragged.contentViewportWidth, dragged.contentScrollX)
        assertEquals(fitted.copy(), dragged.fitted().copy(zoom = 1f))
    }

    @Test
    fun theSynthesizerScreenPageOnlyReturnsToTheMenuFromShift() {
        val navigation = JammerNavigation()
        navigation.openSynthScreen()
        assertEquals(AppMode.SynthScreen, navigation.mode)
        navigation.back()
        assertEquals(AppMode.SynthScreen, navigation.mode)
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Menu, navigation.mode)
    }
}
