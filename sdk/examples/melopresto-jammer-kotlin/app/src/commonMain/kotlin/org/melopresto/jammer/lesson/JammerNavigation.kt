// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

sealed interface AppMode {
    data object Menu : AppMode
    data object Play : AppMode
    data object StageSetup : AppMode
    data object StageFinish : AppMode
    /** The chosen synthesizer's own screen above a button-field. */
    data object SynthScreen : AppMode
    data object Exit : AppMode
}

class JammerNavigation(
    initialMode: AppMode = AppMode.Menu,
    playModePort: PlayModePort = PlayModePort {},
    stagePlayPort: StagePlayPort = StagePlayPort {},
) {
    val playMode = PlayModeController(playModePort, stagePlayPort)
    var mode: AppMode = initialMode
        private set

    init {
        if (initialMode == AppMode.Play || initialMode == AppMode.SynthScreen) playMode.enter()
    }

    fun openSynthScreen() {
        playMode.enter()
        mode = AppMode.SynthScreen
    }

    fun openPlay() {
        playMode.enter()
        mode = AppMode.Play
    }

    fun prepareStagePlay() {
        if (mode == AppMode.Menu) mode = AppMode.StageSetup
    }

    fun startStagePlay() {
        if (mode != AppMode.StageSetup) return
        playMode.enter(stage = true)
        mode = AppMode.Play
    }

    fun leaveStagePage() {
        if (mode == AppMode.StageSetup || mode == AppMode.StageFinish) mode = AppMode.Menu
    }

    fun onShiftModeChanged(active: Boolean) { playMode.shiftChanged(active) }

    fun back() {
        if (mode == AppMode.Menu) mode = AppMode.Exit
        else leaveStagePage()
    }

    fun returnToMenuFromShift() {
        val wasStage = playMode.isStage
        if (playMode.exitFromShift()) mode = if (wasStage) AppMode.StageFinish else AppMode.Menu
    }

}
