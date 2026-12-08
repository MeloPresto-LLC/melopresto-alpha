// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ShiftCommandControllerTest {
    @Test fun cancellingOneButtonKeepsTheOtherHeldAndDiscardsTheInterruptedCommand() {
        for ((first, second) in listOf(
            ShiftRockerKey.VolumeUp to ShiftRockerKey.VolumeDown,
            ShiftRockerKey.VolumeDown to ShiftRockerKey.VolumeUp,
        )) {
            val controller = ShiftCommandController()
            controller.onRockerDown(first)
            controller.onRockerDown(second)
            controller.onPresetSelection(2)
            assertEquals(ShiftEffects(), controller.onRockerCancelled(first))
            assertTrue(controller.isShiftActive)
            assertNull(controller.pendingPresetIndex)
            assertEquals(ShiftEffects(reconcileAllOff = true), controller.onRockerUp(second))
            assertFalse(controller.isShiftActive)
        }
    }

    @Test fun eitherVolumeButtonKeepsShiftActiveUntilTheLastRelease() {
        for (first in ShiftRockerKey.entries) {
            val other = ShiftRockerKey.entries.single { it != first }
            val controller = ShiftCommandController()
            val notes = PointerNoteState()
            controller.onRockerChanged(first, true, notes)
            assertTrue(controller.isShiftActive)
            controller.onRockerChanged(other, true, notes)
            controller.onRockerChanged(other, true, notes)
            assertEquals(ShiftEffects(), controller.onRockerChanged(first, false, notes))
            assertTrue(controller.isShiftActive)
            assertEquals(ShiftEffects(reconcileAllOff = true), controller.onRockerChanged(other, false, notes))
            assertFalse(controller.isShiftActive)
        }
    }

    @Test fun shiftTi0FirstReturnsHomeImmediatelyAndLaterTi0DoesNot() {
        val controller = ShiftCommandController()
        val ti0 = ShiftCommandButton(ShiftTransposeDelta(-1, 3), isTi0 = true)
        assertEquals(ShiftEffects(), controller.onShiftTouch(0L, ti0))
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        assertEquals(ShiftEffects(), controller.onShiftTouch(0L, null))
        assertEquals(
            ShiftEffects(reconcileAllOff = true, returnHome = true),
            controller.onShiftTouch(1L, ti0),
        )
        assertNull(controller.onRockerUp(ShiftRockerKey.VolumeUp).transposeReference)

        controller.onRockerDown(ShiftRockerKey.VolumeDown)
        controller.onShiftTouch(2L, ShiftCommandButton(ShiftTransposeDelta(0, 1)))
        assertEquals(ShiftEffects(), controller.onShiftTouch(3L, ti0))
    }
    @Test fun shiftDo0ThenTi0ChangesReferencePitchOnRelease() {
        val controller = ShiftCommandController()
        val ti0 = ShiftCommandButton(ShiftTransposeDelta(-1, 3), isTi0 = true)
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onShiftTouch(1L, ShiftCommandButton(ShiftTransposeDelta(0, 0)))
        assertEquals(
            ShiftEffects(),
            controller.onShiftTouch(2L, ti0),
        )
        assertEquals(
            ShiftEffects(reconcileAllOff = true, transposeReference = ti0.deltaFromDo0),
            controller.onRockerUp(ShiftRockerKey.VolumeUp),
        )
    }
    @Test fun ti0HeldBeforeShiftCannotTriggerHome() {
        val controller = ShiftCommandController()
        val ti0 = ShiftCommandButton(ShiftTransposeDelta(-1, 3), isTi0 = true)
        controller.onRockerDown(ShiftRockerKey.VolumeUp, activeOrdinaryPointers = setOf(7L))
        assertEquals(ShiftEffects(), controller.onShiftTouch(7L, ti0))
        assertTrue(controller.shouldSuppressOrdinaryTouch(7L))
        controller.onPointerReleased(7L)
        assertEquals(ShiftEffects(reconcileAllOff = true, returnHome = true), controller.onShiftTouch(8L, ti0))
    }
    @Test fun presetCommitsOnlyOnLastVolumeReleaseAndNeverSoundsACommandNote() {
        val controller=ShiftCommandController()
        assertEquals(ShiftEffects(),controller.onPresetSelection(1))
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onRockerDown(ShiftRockerKey.VolumeDown)
        assertEquals(ShiftEffects(),controller.onPresetSelection(1))
        assertEquals(ShiftEffects(),controller.onRockerUp(ShiftRockerKey.VolumeUp))
        assertEquals(ShiftEffects(reconcileAllOff=true,tuningPreset=1),controller.onRockerUp(ShiftRockerKey.VolumeDown))
        assertEquals(ShiftEffects(),controller.onRockerUp(ShiftRockerKey.VolumeDown))
    }
    @Test fun mixedOrInterruptedPresetCommandsDoNotCommit() {
        val controller=ShiftCommandController()
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onPresetSelection(2)
        controller.onShiftTouch(1,ShiftCommandButton(ShiftTransposeDelta(0,0)))
        assertNull(controller.onRockerUp(ShiftRockerKey.VolumeUp).tuningPreset)
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onPresetSelection(2)
        controller.onLifecycleReset()
        assertNull(controller.onRockerUp(ShiftRockerKey.VolumeUp).tuningPreset)
    }
    @Test fun pitchNamesShowFromTheDo0TapUntilTheLastVolumeRelease() {
        val controller=ShiftCommandController()
        val do0=ShiftCommandButton(ShiftTransposeDelta(0,0))
        val so0=ShiftCommandButton(ShiftTransposeDelta(0,1))
        val la0=ShiftCommandButton(ShiftTransposeDelta(-1,3))
        assertFalse(controller.showsPitchNames)
        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        assertFalse(controller.showsPitchNames,"holding Volume alone shows no pitch-names")
        controller.onShiftTouch(1,do0)
        assertTrue(controller.showsPitchNames,"the Do0 tap shows them")
        controller.onPointerReleased(1)
        assertTrue(controller.showsPitchNames,"lifting the finger keeps them")
        controller.onShiftTouch(2,so0)
        assertTrue(controller.showsPitchNames,"a target keeps them, because another target may follow")
        controller.onShiftTouch(3,la0)
        assertTrue(controller.showsPitchNames)
        controller.onRockerDown(ShiftRockerKey.VolumeDown)
        controller.onRockerUp(ShiftRockerKey.VolumeUp)
        assertTrue(controller.showsPitchNames,"one Volume button still held")
        assertEquals(ShiftTransposeDelta(-1,3),controller.onRockerUp(ShiftRockerKey.VolumeDown).transposeReference)
        assertFalse(controller.showsPitchNames,"releasing Volume removes them")
    }
    @Test fun pitchNamesDoNotShowForAnyOtherShiftSequence() {
        val do0=ShiftCommandButton(ShiftTransposeDelta(0,0))
        val so0=ShiftCommandButton(ShiftTransposeDelta(0,1))
        // A first tap that is not Do0 cancels the command.
        ShiftCommandController().apply {
            onRockerDown(ShiftRockerKey.VolumeUp);onShiftTouch(1,so0)
            assertFalse(showsPitchNames)
            onShiftTouch(2,do0)
            assertFalse(showsPitchNames,"a cancelled command stays cancelled")
        }
        // A tap off every note-button cancels after Do0.
        ShiftCommandController().apply {
            onRockerDown(ShiftRockerKey.VolumeUp);onShiftTouch(1,do0);onShiftTouch(2,null)
            assertFalse(showsPitchNames)
        }
        // A prepared state is a different command.
        ShiftCommandController().apply {
            onRockerDown(ShiftRockerKey.VolumeUp);onPresetSelection(0)
            assertFalse(showsPitchNames)
        }
        ShiftCommandController().apply {
            onRockerDown(ShiftRockerKey.VolumeUp);onShiftTouch(1,do0);onPresetSelection(0)
            assertFalse(showsPitchNames,"choosing a prepared state after Do0 cancels the key change")
        }
        // Leaving the screen ends Shift.
        ShiftCommandController().apply {
            onRockerDown(ShiftRockerKey.VolumeUp);onShiftTouch(1,do0);onLifecycleReset()
            assertFalse(showsPitchNames)
        }
        // Without Volume held a tap is an ordinary note.
        ShiftCommandController().apply {
            onShiftTouch(1,do0)
            assertFalse(showsPitchNames)
        }
    }
    @Test
    fun shiftStaysActiveUntilLastHeldRockerKeyReleases() {
        val controller = ShiftCommandController()

        assertFalse(controller.isShiftActive)
        assertEquals(ShiftEffects(), controller.onRockerDown(ShiftRockerKey.VolumeUp))
        assertTrue(controller.isShiftActive)
        assertEquals(ShiftEffects(), controller.onRockerDown(ShiftRockerKey.VolumeDown))
        assertTrue(controller.isShiftActive)
        assertEquals(ShiftEffects(), controller.onRockerUp(ShiftRockerKey.VolumeUp))
        assertTrue(controller.isShiftActive)
        assertEquals(
            ShiftEffects(reconcileAllOff = true),
            controller.onRockerUp(ShiftRockerKey.VolumeDown),
        )
        assertFalse(controller.isShiftActive)
    }

    @Test
    fun enteringShiftDoesNotEmitAllOffOrNoteOff() {
        val controller = ShiftCommandController()

        val effects = controller.onRockerDown(
            ShiftRockerKey.VolumeUp,
            activeOrdinaryPointers = setOf(41L, 42L),
        )

        assertFalse(effects.reconcileAllOff)
        assertNull(effects.transposeReference)
        assertTrue(controller.shouldSuppressOrdinaryTouch(41L))
        assertTrue(controller.shouldSuppressOrdinaryTouch(42L))
    }

    @Test
    fun validDo0ThenTargetCommitsExactlyOnceOnFinalRockerRelease() {
        val controller = ShiftCommandController()
        val target = ShiftCommandButton(ShiftTransposeDelta(nPer = 1, nGen = -2))

        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        assertEquals(
            ShiftEffects(),
            controller.onShiftTouch(7L, ShiftCommandButton(ShiftTransposeDelta(0, 0))),
        )
        assertEquals(ShiftEffects(), controller.onShiftTouch(7L, target))
        assertEquals(ShiftEffects(), controller.onRockerDown(ShiftRockerKey.VolumeDown))
        assertEquals(ShiftEffects(), controller.onRockerUp(ShiftRockerKey.VolumeUp))

        val commit = controller.onRockerUp(ShiftRockerKey.VolumeDown)

        assertEquals(
            ShiftEffects(reconcileAllOff = true, transposeReference = target.deltaFromDo0),
            commit,
        )
        assertFalse(controller.isShiftActive)
        assertEquals(ShiftEffects(), controller.onRockerUp(ShiftRockerKey.VolumeDown))
    }

    @Test
    fun incompleteInvalidCanceledAndResetSequencesDoNotTranspose() {
        val controller = ShiftCommandController()

        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onShiftTouch(1L, null)
        assertEquals(ShiftEffects(reconcileAllOff = true), controller.onRockerUp(ShiftRockerKey.VolumeUp))

        controller.onRockerDown(ShiftRockerKey.VolumeDown)
        controller.onShiftTouch(2L, ShiftCommandButton(ShiftTransposeDelta(0, 0)))
        assertEquals(
            ShiftEffects(reconcileAllOff = true),
            controller.onRockerUp(ShiftRockerKey.VolumeDown),
        )

        controller.onRockerDown(ShiftRockerKey.VolumeUp)
        controller.onShiftTouch(3L, ShiftCommandButton(ShiftTransposeDelta(0, 0)))
        assertEquals(ShiftEffects(reconcileAllOff = true), controller.onLifecycleReset())
    }

    @Test
    fun shiftedPointersHeldAcrossShiftReleaseAreIgnoredUntilLifted() {
        val controller = ShiftCommandController()

        controller.onRockerDown(ShiftRockerKey.VolumeUp, activeOrdinaryPointers = setOf(5L))
        assertTrue(controller.shouldSuppressOrdinaryTouch(5L))
        controller.onRockerUp(ShiftRockerKey.VolumeUp)
        assertTrue(controller.shouldSuppressOrdinaryTouch(5L))
        controller.onPointerReleased(5L)
        assertFalse(controller.shouldSuppressOrdinaryTouch(5L))
    }
}
