// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

internal class JammerMotionSampleHolder {
    var timestampNs: Long = 0L
        private set
    var valid: Boolean = false
        private set
    var qw: Float = 1.0f
        private set
    var qx: Float = 0.0f
        private set
    var qy: Float = 0.0f
        private set
    var qz: Float = 0.0f
        private set
    var screenQuarterTurns: Int = 0
        private set

    fun updateQuaternion(timestampNs: Long, quaternion: FloatArray, screenQuarterTurns: Int = 0) {
        if (
            timestampNs <= 0L ||
            quaternion.size < 4 ||
            !quaternion[0].isFinite() ||
            !quaternion[1].isFinite() ||
            !quaternion[2].isFinite() ||
            !quaternion[3].isFinite() ||
            screenQuarterTurns !in 0..3
        ) {
            invalidate()
            return
        }
        this.timestampNs = timestampNs
        valid = true
        qw = quaternion[0]
        qx = quaternion[1]
        qy = quaternion[2]
        qz = quaternion[3]
        this.screenQuarterTurns = screenQuarterTurns
    }

    fun invalidate() {
        timestampNs = 0L
        valid = false
        qw = 1.0f
        qx = 0.0f
        qy = 0.0f
        qz = 0.0f
        screenQuarterTurns = 0
    }
}
