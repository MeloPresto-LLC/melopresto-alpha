// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.math.hypot

/**
 * Decides when a press of two fingertips held side by side has been held long
 * enough to measure, and which pair of touch points to measure. It has no
 * platform dependency, so Android and iOS use the same measurement. [fingertipWidthMm]
 * turns the chosen pair into a fingertip width; this class only watches the
 * press.
 *
 * The press is measured once exactly two touches have stayed down for
 * [holdNanos], or when one lifts after at least [minimumNanos]. The pair
 * reported is the one whose separation is the median of the samples in the
 * final [windowNanos], so one stray sample at touch-down or lift-off does not
 * decide the result.
 */
class TwoFingertipPress(
    private val holdNanos: Long = 400_000_000L,
    private val minimumNanos: Long = 150_000_000L,
    private val windowNanos: Long = 250_000_000L,
) {
    data class Point(val x: Float, val y: Float)

    sealed interface State {
        /** No finger, or the press was abandoned too early. */
        data object Waiting : State
        /** One touch only: the second fingertip is missing or the phone merged the two. */
        data object OneTouch : State
        /** More than two touches. */
        data object TooManyTouches : State
        /** Two touches are down and being timed. */
        data object Holding : State
        /** The press is measured; [a] and [b] are the touch points to use. */
        data class Measured(val a: Point, val b: Point) : State
    }

    private data class Sample(val nanos: Long, val a: Point, val b: Point) {
        val separation: Float get() = hypot(a.x - b.x, a.y - b.y)
    }

    private val samples = ArrayList<Sample>()
    private var startedNanos = 0L
    private var singleSinceNanos: Long? = null
    private var awaitingRelease = false
    private var measured: State.Measured? = null

    /** Feed the touches currently down, in any order. */
    fun onTouches(points: List<Point>, nowNanos: Long): State {
        measured?.let { return it }
        if (awaitingRelease) {
            if (points.isEmpty()) awaitingRelease = false
            return State.Waiting
        }
        if (points.size == 2) {
            singleSinceNanos = null
            if (samples.isEmpty()) startedNanos = nowNanos
            samples.add(Sample(nowNanos, points[0], points[1]))
            return if (nowNanos - startedNanos >= holdNanos) finish(nowNanos) else State.Holding
        }
        // A finger lifting ends a two-finger press: measure it if it lasted long enough.
        if (samples.isNotEmpty() && nowNanos - startedNanos >= minimumNanos) return finish(nowNanos)
        samples.clear()
        return when (points.size) {
            0 -> State.Waiting.also { singleSinceNanos = null }
            1 -> {
                // Fingers rarely land or lift together, so one touch is reported only once it has lasted.
                val since = singleSinceNanos ?: nowNanos.also { singleSinceNanos = it }
                if (nowNanos - since >= holdNanos) State.OneTouch else State.Waiting
            }
            else -> State.TooManyTouches.also { singleSinceNanos = null }
        }
    }

    /** Call regularly while fingers are down: still fingers send no touch events. */
    fun onTick(nowNanos: Long): State {
        measured?.let { return it }
        if (awaitingRelease) return State.Waiting
        if (samples.isNotEmpty()) {
            return if (nowNanos - startedNanos >= holdNanos) finish(nowNanos) else State.Holding
        }
        val since = singleSinceNanos ?: return State.Waiting
        return if (nowNanos - since >= holdNanos) State.OneTouch else State.Waiting
    }

    /** Discard the current press. A new press starts once every finger has lifted. */
    fun reset() {
        samples.clear()
        measured = null
        singleSinceNanos = null
        awaitingRelease = true
    }

    private fun finish(nowNanos: Long): State.Measured {
        val recent = samples.filter { nowNanos - it.nanos <= windowNanos }.ifEmpty { listOf(samples.last()) }
        val middle = recent.sortedBy { it.separation }[recent.size / 2]
        return State.Measured(middle.a, middle.b).also { measured = it }
    }
}

/**
 * A player's fingertip width, in millimetres, from one press of two fingertips
 * held side by side: with the sides of the fingers touching, the two touch
 * points are one fingertip width apart wherever they land. [a] and [b] are the
 * touch points in pixels and [pxPerMm] is the screen's scale. Null when the
 * distance is not a believable fingertip width, for example when the fingers
 * were apart or the phone reported one touch twice.
 */
internal fun fingertipWidthMm(
    a: TwoFingertipPress.Point,
    b: TwoFingertipPress.Point,
    pxPerMm: Double,
    minimumMm: Double,
    maximumMm: Double,
): Double? {
    if (!pxPerMm.isFinite() || pxPerMm <= 0.0) return null
    val widthMm = hypot((a.x - b.x).toDouble(), (a.y - b.y).toDouble()) / pxPerMm
    return widthMm.takeIf { it in minimumMm..maximumMm }
}
