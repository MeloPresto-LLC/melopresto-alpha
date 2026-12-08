// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import org.json.JSONObject

/** A short lease for a scripted sensor sample. No timer or worker survives the test. */
internal object DebugMotionInput {
    @Volatile private var untilNs = 0L
    fun active(nowNs: Long = System.nanoTime()): Boolean = nowNs < untilNs

    fun submit(engine: JammerAudioEngine, value: JSONObject): String? {
        if (value.optBoolean("release", false)) { untilNs = 0L; return null }
        val quaternion = value.optJSONArray("quaternion") ?: return "missing quaternion"
        if (quaternion.length() != 4) return "quaternion must contain w, x, y, z"
        val q = FloatArray(4) { quaternion.optDouble(it, Double.NaN).toFloat() }
        if (q.any { !it.isFinite() } || kotlin.math.abs(q.sumOf { (it * it).toDouble() } - 1.0) > 0.01) return "quaternion must be finite and unit length"
        val turns = value.optInt("screen_quarter_turns", 0)
        if (turns !in 0..3) return "screen_quarter_turns must be 0 through 3"
        val now = System.nanoTime()
        untilNs = now + 2_000_000_000L
        // Same raw sample entry point used by the Android sensor listener.
        engine.submitMotionSample(now, true, q[0], q[1], q[2], q[3], turns)
        return null
    }
}

internal fun suppressLiveMotionForDebug(): Boolean = DebugMotionInput.active()
