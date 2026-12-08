// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

enum class ShiftRockerKey {
    VolumeUp,
    VolumeDown,
}

data class ShiftTransposeDelta(
    val nPer: Int,
    val nGen: Int,
)

data class ShiftCommandButton(
    val deltaFromDo0: ShiftTransposeDelta,
    val isTi0: Boolean = false,
)

data class ShiftEffects(
    val reconcileAllOff: Boolean = false,
    val transposeReference: ShiftTransposeDelta? = null,
    val tuningPreset: Int? = null,
    val returnHome: Boolean = false,
)

class ShiftCommandController {
    private enum class SequenceState {
        AwaitingAnchor,
        AwaitingTarget,
        Ready,
        Canceled,
    }

    private val heldRockerKeys = mutableSetOf<ShiftRockerKey>()
    private val suppressedOrdinaryPointers = mutableSetOf<Long>()
    private val heldBeforeShiftPointers = mutableSetOf<Long>()
    private var sequenceState = SequenceState.AwaitingAnchor
    private var pendingTranspose: ShiftTransposeDelta? = null
    private var pendingPreset: Int? = null

    val isShiftActive: Boolean
        get() = heldRockerKeys.isNotEmpty()
    val pendingPresetIndex: Int?
        get() = pendingPreset.takeUnless { sequenceState == SequenceState.Canceled }

    /**
     * True from the `Do0` tap of the Reference Pitch gesture until Volume is
     * released or the command is cancelled. While it is true the button-field
     * shows the name of the pitch each note-button sounds, so the jammist can
     * choose the pitch that moves to `Do0` by name. A target tap keeps it
     * true, because another target may follow before the release.
     */
    val showsPitchNames: Boolean
        get() = isShiftActive && pendingPreset == null &&
            (sequenceState == SequenceState.AwaitingTarget || sequenceState == SequenceState.Ready)

    fun onRockerChanged(key: ShiftRockerKey, pressed: Boolean, notes: PointerNoteState): ShiftEffects =
        if (pressed) onRockerDown(key, notes.activePointerIds()) else onRockerUp(key)

    fun onRockerDown(
        key: ShiftRockerKey,
        activeOrdinaryPointers: Set<Long> = emptySet(),
    ): ShiftEffects {
        val wasActive = isShiftActive
        heldRockerKeys += key
        suppressedOrdinaryPointers += activeOrdinaryPointers
        heldBeforeShiftPointers += activeOrdinaryPointers
        if (!wasActive) {
            sequenceState = SequenceState.AwaitingAnchor
            pendingTranspose = null
            pendingPreset = null
        }
        return ShiftEffects()
    }

    fun onRockerCancelled(key: ShiftRockerKey): ShiftEffects {
        if (key !in heldRockerKeys) return ShiftEffects()
        sequenceState = SequenceState.Canceled
        pendingTranspose = null
        pendingPreset = null
        return onRockerUp(key)
    }

    fun onRockerUp(key: ShiftRockerKey): ShiftEffects {
        if (key !in heldRockerKeys) {
            return ShiftEffects()
        }
        heldRockerKeys -= key
        if (isShiftActive) {
            return ShiftEffects()
        }

        val transpose = pendingTranspose.takeUnless { sequenceState == SequenceState.Canceled }
        val preset = pendingPreset.takeUnless { sequenceState == SequenceState.Canceled }
        sequenceState = SequenceState.AwaitingAnchor
        pendingTranspose = null
        pendingPreset = null
        return ShiftEffects(reconcileAllOff = true, transposeReference = transpose, tuningPreset = preset)
    }

    fun onPresetSelection(index: Int): ShiftEffects {
        if (!isShiftActive) return ShiftEffects()
        if (index !in 0..255 || sequenceState == SequenceState.Canceled || (sequenceState != SequenceState.AwaitingAnchor && pendingPreset == null)) {
            sequenceState = SequenceState.Canceled
            pendingTranspose = null
            pendingPreset = null
        } else {
            sequenceState = SequenceState.Ready
            pendingPreset = index
        }
        return ShiftEffects()
    }

    fun onShiftTouch(pointerId: Long, button: ShiftCommandButton?): ShiftEffects {
        if (!isShiftActive) {
            return ShiftEffects()
        }
        if (pointerId in heldBeforeShiftPointers) {
            return ShiftEffects()
        }
        suppressedOrdinaryPointers += pointerId
        if (button == null && sequenceState == SequenceState.AwaitingAnchor && pendingPreset == null) {
            return ShiftEffects()
        }
        if (button == null || pendingPreset != null) {
            sequenceState = SequenceState.Canceled
            pendingTranspose = null
            pendingPreset = null
            return ShiftEffects()
        }

        val delta = button.deltaFromDo0
        when (sequenceState) {
            SequenceState.AwaitingAnchor -> {
                if (button.isTi0) {
                    sequenceState = SequenceState.Canceled
                    pendingTranspose = null
                    pendingPreset = null
                    return ShiftEffects(reconcileAllOff = true, returnHome = true)
                } else if (delta == ZeroDelta) {
                    sequenceState = SequenceState.AwaitingTarget
                } else {
                    sequenceState = SequenceState.Canceled
                    pendingTranspose = null
                }
            }
            SequenceState.AwaitingTarget -> {
                if (delta != ZeroDelta) {
                    sequenceState = SequenceState.Ready
                    pendingTranspose = delta
                }
            }
            SequenceState.Ready -> {
                if (delta != ZeroDelta) {
                    pendingTranspose = delta
                }
            }
            SequenceState.Canceled -> Unit
        }
        return ShiftEffects()
    }

    fun onPointerReleased(pointerId: Long): ShiftEffects {
        suppressedOrdinaryPointers -= pointerId
        heldBeforeShiftPointers -= pointerId
        return ShiftEffects()
    }

    fun onLifecycleReset(): ShiftEffects {
        val needsReconcile = isShiftActive || suppressedOrdinaryPointers.isNotEmpty()
        heldRockerKeys.clear()
        suppressedOrdinaryPointers.clear()
        heldBeforeShiftPointers.clear()
        sequenceState = SequenceState.AwaitingAnchor
        pendingTranspose = null
        pendingPreset = null
        return ShiftEffects(reconcileAllOff = needsReconcile)
    }

    fun shouldSuppressOrdinaryTouch(pointerId: Long): Boolean = pointerId in suppressedOrdinaryPointers

    private companion object {
        val ZeroDelta = ShiftTransposeDelta(nPer = 0, nGen = 0)
    }
}
