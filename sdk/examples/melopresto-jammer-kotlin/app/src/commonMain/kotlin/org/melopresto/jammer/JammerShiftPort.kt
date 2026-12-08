// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/** The shared Shift gesture's commands; all musical answers come from Rust. */
interface JammerShiftPort {
    fun setShiftActive(active: Boolean)
    fun shiftDeltaFromDo0(nPer: Int, nGen: Int): ShiftTransposeDelta?
    fun transposeReference(delta: ShiftTransposeDelta, capturedNs: Long): Boolean
    fun selectTuningPreset(index: Int, capturedNs: Long): Boolean
    fun notePitchLabelsJson(flatPositionsJson: String): String
    fun silenceNow()
}
