// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

fun interface PlayModePort {
    fun setPlayModeActive(active: Boolean)
}

fun interface StagePlayPort {
    fun setStagePlayActive(active: Boolean)
}

enum class PlayModePhase { Inactive, Playing, Shift }

/** One shared authority for entering Play Mode and allowing its intentional SHIFT exit. */
class PlayModeController(
    private val port: PlayModePort = PlayModePort {},
    private val stagePort: StagePlayPort = StagePlayPort {},
) {
    var phase: PlayModePhase = PlayModePhase.Inactive
        private set

    var isStage: Boolean = false
        private set

    val isActive: Boolean get() = phase != PlayModePhase.Inactive

    fun enter(stage: Boolean = false) {
        if (isActive) return
        phase = PlayModePhase.Playing
        isStage = stage
        port.setPlayModeActive(true)
        if (isStage) stagePort.setStagePlayActive(true)
    }

    fun shiftChanged(active: Boolean) {
        if (isActive) phase = if (active) PlayModePhase.Shift else PlayModePhase.Playing
    }

    fun exitFromShift(): Boolean {
        if (phase != PlayModePhase.Shift) return false
        leave()
        return true
    }

    /** Also release platform state when the app's field is destroyed. */
    fun close() {
        if (isActive) leave()
    }

    private fun leave() {
        phase = PlayModePhase.Inactive
        if (isStage) stagePort.setStagePlayActive(false)
        isStage = false
        port.setPlayModeActive(false)
    }
}
