// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

import kotlin.test.Test
import kotlin.test.assertEquals

class JammerNavigationTest {
    @Test
    fun playingScreensIgnoreBackAndOnlyShiftReturnsToMenu() {
        val transitions = mutableListOf<Boolean>()
        val navigation = JammerNavigation(playModePort = PlayModePort { transitions += it })
        assertEquals(AppMode.Menu, navigation.mode)
        navigation.openPlay()
        assertEquals(AppMode.Play, navigation.mode)
        assertEquals(PlayModePhase.Playing, navigation.playMode.phase)
        assertEquals(listOf(true), transitions)
        navigation.back()
        assertEquals(AppMode.Play, navigation.mode)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Play, navigation.mode)
        navigation.onShiftModeChanged(true)
        assertEquals(PlayModePhase.Shift, navigation.playMode.phase)
        navigation.onShiftModeChanged(false)
        assertEquals(PlayModePhase.Playing, navigation.playMode.phase)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Play, navigation.mode)
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Menu, navigation.mode)
        assertEquals(listOf(true, false), transitions)
        navigation.openSynthScreen()
        assertEquals(AppMode.SynthScreen, navigation.mode)
        navigation.back()
        assertEquals(AppMode.SynthScreen, navigation.mode)
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Menu, navigation.mode)
        assertEquals(listOf(true, false, true, false), transitions)
        navigation.back()
        assertEquals(AppMode.Exit, navigation.mode)
        navigation.back()
        assertEquals(AppMode.Exit, navigation.mode)
    }

    @Test
    fun playModePolicyIsEnteredOnceForAnInitiallyPlayingField() {
        val transitions = mutableListOf<Boolean>()
        val navigation = JammerNavigation(AppMode.Play, PlayModePort { transitions += it })
        navigation.openPlay()
        navigation.onShiftModeChanged(true)
        navigation.onShiftModeChanged(false)
        assertEquals(PlayModePhase.Playing, navigation.playMode.phase)
        assertEquals(listOf(true), transitions)
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(listOf(true, false), transitions)
    }

    @Test
    fun stagePrepIsOptionalAndOnlyStageEntryAppliesStagePolicy() {
        val playEvents = mutableListOf<Boolean>()
        val stageEvents = mutableListOf<Boolean>()
        val navigation = JammerNavigation(
            playModePort = PlayModePort { playEvents += it },
            stagePlayPort = StagePlayPort { stageEvents += it },
        )
        navigation.prepareStagePlay()
        assertEquals(AppMode.StageSetup, navigation.mode)
        navigation.back()
        assertEquals(AppMode.Menu, navigation.mode)
        assertEquals(emptyList(), playEvents)
        assertEquals(emptyList(), stageEvents)

        navigation.openPlay()
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Menu, navigation.mode)
        assertEquals(emptyList(), stageEvents)

        navigation.prepareStagePlay()
        navigation.startStagePlay()
        assertEquals(AppMode.Play, navigation.mode)
        assertEquals(true, navigation.playMode.isStage)
        navigation.back()
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.Play, navigation.mode)
        assertEquals(listOf(true), stageEvents)
        navigation.onShiftModeChanged(true)
        navigation.returnToMenuFromShift()
        assertEquals(AppMode.StageFinish, navigation.mode)
        assertEquals(false, navigation.playMode.isStage)
        assertEquals(listOf(true, false), stageEvents)
        assertEquals(listOf(true, false, true, false), playEvents)
        navigation.leaveStagePage()
        assertEquals(AppMode.Menu, navigation.mode)
    }
}
