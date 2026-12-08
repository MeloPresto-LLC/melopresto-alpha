// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/**
 * Turns the app's Blue Axis cue into start and stop commands for a
 * continuous vibration. It has no Android dependency, so it is unit-testable on
 * the JVM; [JammerBlueAxisHaptics] wraps it with the actual Vibrator.
 *
 * The app's audio layer says, at sensor cadence, whether the cue applies: a Blue Note is
 * held and the Blue Axis is at or very close to a just-intonation landing. The
 * vibration starts as soon as the cue applies and stops once the cue has been
 * absent for [releaseNanos], so a hand hovering on the edge of a landing does
 * not make the motor stutter.
 */
class BlueAxisCueGate(private val releaseNanos: Long = DEFAULT_RELEASE_NANOS) {
    enum class Command { START, STOP, NONE }

    private var vibrating = false
    private var lastActiveNanos = 0L

    fun onCue(active: Boolean, nowNanos: Long): Command {
        if (active) {
            lastActiveNanos = nowNanos
            if (!vibrating) {
                vibrating = true
                return Command.START
            }
            return Command.NONE
        }
        if (vibrating && nowNanos - lastActiveNanos >= releaseNanos) {
            vibrating = false
            return Command.STOP
        }
        return Command.NONE
    }

    /** Forget the state; returns whether a vibration was running and must be stopped. */
    fun reset(): Boolean {
        val wasVibrating = vibrating
        vibrating = false
        return wasVibrating
    }

    companion object {
        const val DEFAULT_RELEASE_NANOS = 80_000_000L
    }
}
