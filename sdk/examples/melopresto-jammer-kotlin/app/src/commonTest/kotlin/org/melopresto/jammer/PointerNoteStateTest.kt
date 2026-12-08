// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class PointerNoteStateTest {
    @Test fun cancelledFingerCannotRearmByCrossingAnEmptyGapAfterTheViewMoves(){
        val state=PointerNoteState();state.replacePointer(1L,setOf(50));state.cancelForLifecycle()
        state.replacePointer(1L,emptySet())
        assertEquals(emptySet(),state.replacePointer(1L,setOf(51)).noteOns)
        state.releasePointer(1L)
        assertEquals(setOf(51),state.replacePointer(1L,setOf(51)).noteOns)
    }
    @Test
    fun sharedNoteStaysOnUntilLastOwningPointerReleases() {
        val state = PointerNoteState()

        assertEquals(setOf(50), state.replacePointer(1L, setOf(50)).noteOns)
        assertEquals(emptySet(), state.replacePointer(2L, setOf(50)).noteOns)
        assertEquals(emptySet(), state.releasePointer(1L).noteOffs)
        assertEquals(setOf(50), state.activeNotes())
        assertEquals(setOf(50), state.releasePointer(2L).noteOffs)
        assertEquals(emptySet(), state.activeNotes())
    }

    @Test
    fun movingPointerTurnsOffExitedNotesAndTurnsOnEnteredNotes() {
        val state = PointerNoteState()

        state.replacePointer(1L, setOf(50, 51))
        val changes = state.replacePointer(1L, setOf(51, 52))

        assertEquals(setOf(52), changes.noteOns)
        assertEquals(setOf(50), changes.noteOffs)
        assertEquals(setOf(51, 52), state.activeNotes())
    }

    @Test
    fun allOffClearsPointersAndReportsLifecycleReset() {
        val state = PointerNoteState()

        state.replacePointer(1L, setOf(50))
        state.replacePointer(2L, setOf(51))
        val changes = state.allOff()

        assertTrue(changes.allOff)
        assertEquals(setOf(50, 51), changes.noteOffs)
        assertEquals(emptySet(), state.activeNotes())
        assertFalse(state.releasePointer(1L).noteOffs.isNotEmpty())
    }

    @Test
    fun activePointerIdsReportsHeldOrdinaryTouches() {
        val state = PointerNoteState()

        state.replacePointer(1L, setOf(50))
        state.replacePointer(2L, emptySet())
        state.replacePointer(3L, setOf(51, 52))

        assertEquals(setOf(1L, 3L), state.activePointerIds())
    }

    @Test
    fun lifecycleCancelIgnoresLateMovesUntilOldPointerReleases() {
        val state = PointerNoteState()
        state.replacePointer(1L, setOf(50))

        assertEquals(setOf(50), state.cancelForLifecycle().noteOffs)
        assertEquals(emptySet(), state.replacePointer(1L, setOf(51)).noteOns)
        assertEquals(emptySet(), state.activeNotes())
        state.releasePointer(1L)
        assertEquals(setOf(52), state.replacePointer(1L, setOf(52)).noteOns)
    }
}
