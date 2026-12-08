// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package org.melopresto.jammer

import kotlinx.cinterop.ByteVar
import kotlinx.cinterop.CPointer
import kotlinx.cinterop.get
import kotlinx.cinterop.toKString
import melo_ios_kernel.melo_ios_dtf0_note_for_period_generator
import melo_ios_kernel.melo_ios_is_diatonic
import melo_ios_kernel.melo_ios_note_name_display_label
import melo_ios_kernel.melo_ios_pane_layout_json
import melo_ios_kernel.melo_ios_prepare_touch_hits
import melo_ios_kernel.melo_ios_prepared_touch_hits
import melo_ios_kernel.melo_ios_prepared_touch_hits_free
import melo_ios_kernel.melo_ios_string_free
import melo_ios_kernel.melo_ios_touch_hits_json
import melo_ios_kernel.melo_ios_universal_defaults_json

/** Kotlin/Native adapter for the Rust Kernel C interface. */
class IosKernelGeometry : KernelGeometry {
    override fun paneLayoutJson(
        width: Double,
        height: Double,
        pxPerMm: Double,
        fingerWidthMm: Double,
        mirrored: Boolean,
        anchorNGen: Int,
        anchorOctave: Int,
    ): String = ownedString(
        melo_ios_pane_layout_json(width, height, pxPerMm, fingerWidthMm, mirrored, anchorNGen, anchorOctave),
    )

    override fun touchHitsJson(layoutJson: String, x: Double, y: Double): String =
        ownedString(melo_ios_touch_hits_json(layoutJson, x, y))

    override fun prepareHits(layoutJson: String): PreparedHits {
        var pane = melo_ios_prepare_touch_hits(layoutJson)
        require(pane != null) { "The Rust Kernel refused the pane layout" }
        return object : PreparedHits {
            override fun hits(x: Double, y: Double): List<FieldPoint> {
                val prepared = checkNotNull(pane) { "The pane layout has been closed" }
                val result = requireNotNull(melo_ios_prepared_touch_hits(prepared, x, y)) {
                    "The Rust Kernel refused the touch"
                }
                return List(result[0]) { index ->
                    FieldPoint(result[2 * index + 1], result[2 * index + 2])
                }
            }

            override fun close() {
                melo_ios_prepared_touch_hits_free(pane)
                pane = null
            }
        }
    }

    override fun noteNameDisplayLabel(nPer: Int, nGen: Int): String =
        ownedString(melo_ios_note_name_display_label(nPer, nGen))

    override fun isDiatonic(nGen: Int): Boolean = melo_ios_is_diatonic(nGen)

    override fun noteForPeriodGenerator(nPer: Int, nGen: Int): Int? =
        melo_ios_dtf0_note_for_period_generator(nPer, nGen).takeUnless { it < 0 }

    override fun universalDefaultsJson(): String = ownedString(melo_ios_universal_defaults_json())

    private fun ownedString(pointer: CPointer<ByteVar>?): String {
        require(pointer != null) { "The Rust Kernel refused the request" }
        return try {
            pointer.toKString()
        } finally {
            melo_ios_string_free(pointer)
        }
    }
}
