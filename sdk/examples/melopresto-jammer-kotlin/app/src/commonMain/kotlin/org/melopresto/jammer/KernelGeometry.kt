// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

data class FieldPoint(val nPer: Int, val nGen: Int)

/** Hit queries for a single pane, owned by the field displaying it. */
interface PreparedHits {
    fun hits(x: Double, y: Double): List<FieldPoint>
    fun close()
}

/** Provides canonical instrument geometry and note-button facts from the Kernel. */
interface KernelGeometry {
    fun paneLayoutJson(
        width: Double,
        height: Double,
        pxPerMm: Double,
        fingerWidthMm: Double,
        mirrored: Boolean,
        anchorNGen: Int,
        anchorOctave: Int,
    ): String

    fun touchHitsJson(layoutJson: String, x: Double, y: Double): String

    fun prepareHits(layoutJson: String): PreparedHits = object : PreparedHits {
        override fun hits(x: Double, y: Double): List<FieldPoint> =
            parseHits(touchHitsJson(layoutJson, x, y))

        override fun close() = Unit
    }

    fun noteNameDisplayLabel(nPer: Int, nGen: Int): String
    fun isDiatonic(nGen: Int): Boolean
    fun noteForPeriodGenerator(nPer: Int, nGen: Int): Int?
    fun universalDefaultsJson(): String
}

private fun parseHits(json: String): List<FieldPoint> = Json.parseToJsonElement(json).jsonArray.map { element ->
    val point = element.jsonObject.getValue("lattice_point").jsonObject
    FieldPoint(point.getValue("nPer").jsonPrimitive.int, point.getValue("nGen").jsonPrimitive.int)
}
