// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import org.melopresto.jammer.uniffi.MeloApiException
import org.melopresto.jammer.uniffi.whobawiPaneLayoutJson

/** One view of the button field: the note class and octave at the centre of the screen. */
internal data class ViewAnchor(val nGen: Int, val octave: Int)

/**
 * The view shifts the phone screen offers, in the order of its buttons. Which
 * shifts to offer is this app's choice; the Kernel only says whether a view
 * exists (`KERN-002`).
 */
internal fun viewShifts(current: ViewAnchor): List<Pair<String, ViewAnchor>> = listOf(
    "← Notes" to current.copy(nGen = current.nGen - 1),
    "↓ Register" to current.copy(octave = current.octave - 1),
    "Re0" to ViewAnchor(nGen = 0, octave = 0),
    "↑ Register" to current.copy(octave = current.octave + 1),
    "Notes →" to current.copy(nGen = current.nGen + 1),
)

private const val PROBE_PANE_PX = 200.0
private const val PROBE_PX_PER_MM = 4.0

/**
 * True when the Kernel can centre a view on [anchor]. The Kernel's layout
 * refuses an anchor that names a note it does not have, so this asks for a
 * small layout and reports whether the Kernel refused.
 */
internal fun viewAnchorExists(anchor: ViewAnchor): Boolean = try {
    whobawiPaneLayoutJson(
        width = PROBE_PANE_PX,
        height = PROBE_PANE_PX,
        pxPerMm = PROBE_PX_PER_MM,
        fingerWidthMm = UniversalDefaults.fingertipWidthMm,
        mirrored = false,
        anchorNGen = anchor.nGen,
        anchorOctave = anchor.octave,
    )
    true
} catch (refused: MeloApiException) {
    false
}
