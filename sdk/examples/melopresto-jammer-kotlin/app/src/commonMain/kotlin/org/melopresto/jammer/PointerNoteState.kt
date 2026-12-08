// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

data class NoteChanges(
    val noteOns: Set<Int> = emptySet(),
    val noteOffs: Set<Int> = emptySet(),
    val allOff: Boolean = false,
)

class PointerNoteState {
    private val notesByPointer = mutableMapOf<Long, Set<Int>>()
    private val ownersByNote = mutableMapOf<Int, MutableSet<Long>>()
    private val lifecycleCancelledPointers = mutableSetOf<Long>()

    fun replacePointer(pointerId: Long, notes: Set<Int>): NoteChanges {
        if (pointerId in lifecycleCancelledPointers) {
            return NoteChanges()
        }
        val previous = notesByPointer[pointerId].orEmpty()
        if (previous == notes) {
            return NoteChanges()
        }

        val exited = previous - notes
        val entered = notes - previous
        val noteOffs = mutableSetOf<Int>()
        val noteOns = mutableSetOf<Int>()

        for (note in exited) {
            val owners = ownersByNote[note] ?: continue
            owners.remove(pointerId)
            if (owners.isEmpty()) {
                ownersByNote.remove(note)
                noteOffs += note
            }
        }

        if (notes.isEmpty()) {
            notesByPointer.remove(pointerId)
        } else {
            notesByPointer[pointerId] = notes
        }

        for (note in entered) {
            val owners = ownersByNote.getOrPut(note) { mutableSetOf() }
            if (owners.isEmpty()) {
                noteOns += note
            }
            owners += pointerId
        }

        return NoteChanges(noteOns = noteOns, noteOffs = noteOffs)
    }

    fun releasePointer(pointerId: Long): NoteChanges {
        lifecycleCancelledPointers.remove(pointerId)
        return replacePointer(pointerId, emptySet())
    }

    fun allOff(): NoteChanges {
        val active = activeNotes()
        notesByPointer.clear()
        ownersByNote.clear()
        return NoteChanges(noteOffs = active, allOff = true)
    }

    fun cancelForLifecycle(): NoteChanges {
        lifecycleCancelledPointers += notesByPointer.keys
        return allOff()
    }

    fun activeNotes(): Set<Int> = ownersByNote.keys.toSet()

    fun activePointerIds(): Set<Long> = notesByPointer.keys.toSet()
}
