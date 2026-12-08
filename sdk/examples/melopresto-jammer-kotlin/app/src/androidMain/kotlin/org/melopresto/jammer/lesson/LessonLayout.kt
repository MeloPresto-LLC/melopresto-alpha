// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.lesson

import org.json.JSONArray
import org.json.JSONObject
import org.melopresto.jammer.ViewAnchor
import org.melopresto.jammer.uniffi.whobawiPaneViewAnchorsForNotesJson
import kotlin.math.abs

/** Choose among Kernel-proven views; never shrink calibrated note-buttons or
 * start an assessment whose targets are absent. Prefer the usual Re0 view. */
internal fun lessonViewAnchor(
    width: Double, height: Double, pxPerMm: Double, fingerWidthMm: Double,
    mirrored: Boolean, notes: List<LessonNote>,
): ViewAnchor? {
    val points = JSONArray()
    notes.distinctBy { it.nPer to it.nGen }.forEach {
        points.put(JSONObject().put("nPer", it.nPer).put("nGen", it.nGen))
    }
    val candidates = JSONObject(whobawiPaneViewAnchorsForNotesJson(
        width, height, pxPerMm, fingerWidthMm, mirrored, points.toString(),
    )).getJSONArray("anchors")
    return (0 until candidates.length()).map {
        val anchor = candidates.getJSONObject(it)
        ViewAnchor(anchor.getInt("n_gen"), anchor.getInt("octave"))
    }.minWithOrNull(compareBy<ViewAnchor> { abs(it.octave) }.thenBy { abs(it.nGen) }.thenBy { it.nGen })
}
