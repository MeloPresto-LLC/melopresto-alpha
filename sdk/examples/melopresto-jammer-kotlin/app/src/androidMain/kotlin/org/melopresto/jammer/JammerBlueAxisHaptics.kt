// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.os.VibrationEffect
import android.os.Vibrator

/**
 * The Blue Axis vibration cue, all in the UI layer.
 *
 * The Blue Axis pitch is continuous: it never snaps to a landing. This adds a
 * felt landmark instead. While a Blue Note (Me, Te or Fi) is held and the axis
 * is at or very close to one of its just-intonation landings, the phone
 * vibrates continuously; it is still everywhere else, and whenever no Blue
 * Note is held.
 *
 * This class knows nothing about tuning or notes. The app's audio layer decides
 * whether the cue applies and publishes one yes-or-no value; [BlueAxisCueGate]
 * turns that into start and stop commands; this class only runs the motor. The
 * Kernel supplies only which notes are Blue Notes and where the landings are.
 */
class JammerBlueAxisHaptics(private val vibrator: Vibrator?) {
    private val gate = BlueAxisCueGate()
    private val enabled: Boolean = vibrator?.hasVibrator() == true

    /** Feed the audio layer's current cue. Cheap; safe to call at sensor cadence. */
    fun onCue(active: Boolean, nowNanos: Long) {
        when (gate.onCue(active, nowNanos)) {
            BlueAxisCueGate.Command.START -> start()
            BlueAxisCueGate.Command.STOP -> cancel()
            BlueAxisCueGate.Command.NONE -> Unit
        }
    }

    /** Stop any running vibration, for example on pause or when motion input is lost. */
    fun stop() {
        if (gate.reset()) {
            cancel()
        }
    }

    private fun start() {
        val vib = vibrator ?: return
        if (!enabled) return
        try {
            // One long pulse repeated from its start: a steady vibration until cancelled.
            vib.vibrate(
                VibrationEffect.createWaveform(
                    longArrayOf(0L, PULSE_MILLIS),
                    intArrayOf(0, AMPLITUDE),
                    0,
                ),
            )
        } catch (_: Throwable) {
            // The cue is not essential; a vibrator quirk must never interrupt play.
        }
    }

    private fun cancel() {
        try {
            vibrator?.cancel()
        } catch (_: Throwable) {
        }
    }

    private companion object {
        // Light and steady. Owner-tunable.
        const val PULSE_MILLIS = 500L
        const val AMPLITUDE = 90 // 1..255
    }
}
