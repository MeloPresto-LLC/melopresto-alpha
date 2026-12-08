// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class NoteButtonLabelsTest {
    private val reference = NoteButtonLabels.MeasuringTextSizePx

    private fun blockHeight(size: Float) = 2f * NoteButtonLabels.LineHeightInTextSizes * size

    @Test fun theTextFillsTheRoomAButtonHas() {
        // A note name 2.4 text sizes wide, on a button 190 px across.
        val size = NoteButtonLabels.textSizePx(buttonDiameterPx = 190f, widestLinePx = 2.4f * reference)
        // Two lines of it use the whole height the button gives them.
        assertEquals(190f * NoteButtonLabels.BlockHeightShare, blockHeight(size), 0.01f)
        // That is far larger than the 11 sp (about 29 px) the labels used to be.
        assertTrue(size > 45f, "size $size")
    }

    @Test fun theTextGrowsAndShrinksWithTheButton() {
        val small = NoteButtonLabels.textSizePx(buttonDiameterPx = 76f, widestLinePx = 2.4f * reference)
        val large = NoteButtonLabels.textSizePx(buttonDiameterPx = 190f, widestLinePx = 2.4f * reference)
        assertEquals(large / small, 190f / 76f, 0.001f)
        assertTrue(blockHeight(small) <= 76f * NoteButtonLabels.BlockHeightShare + 0.001f)
    }

    @Test fun aWideLineLimitsTheTextToTheButtonsWidth() {
        // A line 5 text sizes wide cannot be as tall as the height alone allows.
        val size = NoteButtonLabels.textSizePx(buttonDiameterPx = 190f, widestLinePx = 5f * reference)
        assertEquals(190f * NoteButtonLabels.LineWidthShare, 5f * size, 0.01f)
        assertTrue(blockHeight(size) < 190f * NoteButtonLabels.BlockHeightShare)
    }

    @Test fun theTwoLinesSitOneLineHeightApartAboutTheButtonCentre() {
        val size = 20f
        val upper = NoteButtonLabels.noteNameBaselineY(centreY = 100f, textSizePx = size)
        val lower = NoteButtonLabels.pitchNameBaselineY(centreY = 100f, textSizePx = size)
        assertEquals(NoteButtonLabels.LineHeightInTextSizes * size, lower - upper, 0.001f)
        // A single centred line has its baseline at centre + 0.34 text sizes;
        // the two lines' baselines are equally far above and below that.
        assertEquals(NoteButtonLabels.singleLineBaselineY(100f, size), (upper + lower) / 2f, 0.001f)
        assertEquals(100f + NoteButtonLabels.BaselineBelowCentreInTextSizes * size, NoteButtonLabels.singleLineBaselineY(100f, size), 0.001f)
    }

    @Test fun theSpokenDescriptionNamesThePitchOnlyWhenOneIsShown() {
        assertEquals("Do₀ note center", NoteButtonLabels.description("Do₀", null))
        assertEquals("Do₀ note center, pitch C4", NoteButtonLabels.description("Do₀", "C4"))
    }

    @Test fun impossibleSizesAreRefused() {
        assertFailsWith<IllegalArgumentException> { NoteButtonLabels.textSizePx(0f, 10f) }
        assertFailsWith<IllegalArgumentException> { NoteButtonLabels.textSizePx(100f, 0f) }
    }
}
