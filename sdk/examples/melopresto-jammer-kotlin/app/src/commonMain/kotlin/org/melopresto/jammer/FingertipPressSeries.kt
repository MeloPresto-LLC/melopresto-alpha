// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/**
 * A fingertip measurement is the average of several presses, because one
 * press varies with how the fingers happen to be squeezed together. This
 * counts the presses down and averages them. It has no platform dependency,
 * so both phone apps use it. Each width it is given has already been
 * measured, and accepted as a usable width, by [fingertipWidthMm].
 */
class FingertipPressSeries(val pressCount: Int = DEFAULT_PRESS_COUNT) {
    private val widthsMm = ArrayList<Double>()

    init {
        require(pressCount >= 1)
    }

    /** How many presses are still needed. */
    val remaining: Int get() = pressCount - widthsMm.size

    /** The widths measured so far, in the order pressed. */
    val widths: List<Double> get() = widthsMm.toList()

    /**
     * Add one press. Returns the average of all the presses once the last one
     * is in, and `null` while more are needed. Presses beyond the count are
     * ignored and return the same average.
     */
    fun add(widthMm: Double): Double? {
        if (remaining > 0) widthsMm.add(widthMm)
        return if (remaining == 0) widthsMm.average() else null
    }

    companion object {
        const val DEFAULT_PRESS_COUNT = 3
    }
}
