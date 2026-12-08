// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package org.melopresto.jammer

import kotlinx.cinterop.IntVar
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import melo_ios_kernel.melo_ios_audio_shift_delta_from_do0
import kotlin.test.Test
import kotlin.test.assertEquals

class IosShiftFfiTest {
    @Test
    fun shiftDeltaUsesTheSharedKernelDo0Origin() = memScoped {
        val nPer = alloc<IntVar>()
        val nGen = alloc<IntVar>()
        assertEquals(1.toUByte(), melo_ios_audio_shift_delta_from_do0(1, -2, nPer.ptr, nGen.ptr))
        assertEquals(0, nPer.value)
        assertEquals(0, nGen.value)
        assertEquals(0.toUByte(), melo_ios_audio_shift_delta_from_do0(0, 18, nPer.ptr, nGen.ptr))
    }
}
