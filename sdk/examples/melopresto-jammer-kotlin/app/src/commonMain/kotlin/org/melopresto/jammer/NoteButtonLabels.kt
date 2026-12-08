// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/**
 * How a note-button shows its text. Ordinarily it shows one line, its note
 * name (`Do₀`). While the jammist changes key it shows two lines: its note
 * name above and the name of the pitch it sounds below (`Do₀` over `C4`).
 *
 * Every line is one size, taken from the button's diameter so that the text
 * uses the room the button has: the largest size at which two lines fit the
 * button's height and the widest line fits its width. The note name keeps that
 * size whether or not a pitch name is under it. These are this app's drawing
 * choices; the names themselves come from Rust.
 */
internal object NoteButtonLabels {
    /** The two lines together may be this share of the button's diameter tall. */
    const val BlockHeightShare = 0.68f

    /** One line's height, with the space under it, in text sizes. */
    const val LineHeightInTextSizes = 1.18f

    /** The widest line may be this share of the button's diameter wide. */
    const val LineWidthShare = 0.8f

    /** From a line's vertical centre down to its baseline, in text sizes. */
    const val BaselineBelowCentreInTextSizes = 0.34f

    /** The text size at which the caller measures line widths; a line's width is proportional to its text size. */
    const val MeasuringTextSizePx = 100f

    /** Pitch names as wide as any the field shows, measured so that the text size does not change when pitch names appear. */
    val WidestPitchNameSamples = listOf("G♯10", "G♭-3", "G𝄪-3")

    /**
     * The text size of every line on a button [buttonDiameterPx] across.
     * [widestLinePx] is the width of the widest line, measured at
     * [MeasuringTextSizePx].
     */
    fun textSizePx(buttonDiameterPx: Float, widestLinePx: Float): Float {
        require(buttonDiameterPx > 0f && widestLinePx > 0f)
        val byHeight = buttonDiameterPx * BlockHeightShare / (2f * LineHeightInTextSizes)
        val byWidth = MeasuringTextSizePx * buttonDiameterPx * LineWidthShare / widestLinePx
        return minOf(byHeight, byWidth)
    }

    /** The baseline of a note name shown alone, for a button centred at [centreY]. */
    fun singleLineBaselineY(centreY: Float, textSizePx: Float): Float =
        centreY + textSizePx * BaselineBelowCentreInTextSizes

    /** The baseline of the upper line (the note name), for a button centred at [centreY]. */
    fun noteNameBaselineY(centreY: Float, textSizePx: Float): Float =
        centreY + textSizePx * (BaselineBelowCentreInTextSizes - LineHeightInTextSizes / 2f)

    /** The baseline of the lower line (the pitch name), for a button centred at [centreY]. */
    fun pitchNameBaselineY(centreY: Float, textSizePx: Float): Float =
        centreY + textSizePx * (BaselineBelowCentreInTextSizes + LineHeightInTextSizes / 2f)

    /** What a screen reader says for a note-button, with its pitch name when one is shown. */
    fun description(noteName: String, pitchName: String?): String =
        if (pitchName == null) "$noteName note center" else "$noteName note center, pitch $pitchName"
}
