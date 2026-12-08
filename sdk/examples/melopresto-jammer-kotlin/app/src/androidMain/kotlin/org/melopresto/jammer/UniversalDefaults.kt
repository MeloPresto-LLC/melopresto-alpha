// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import org.json.JSONObject
import org.melopresto.jammer.uniffi.universalDefaultsJson

/**
 * The Kernel's universal defaults that this app uses, read once from the
 * Kernel's table. The app never writes one of these values itself.
 */
internal object UniversalDefaults {
    private val table = JSONObject(universalDefaultsJson())

    /** The fingertip width, in millimetres, the instrument uses until a player has set their own. */
    val fingertipWidthMm: Double = table.getDouble("fingertip_width_mm")

    /** The narrowest and the widest fingertip, in millimetres, accepted as a measurement or a setting. */
    val fingertipWidthMinMm: Double = table.getDouble("fingertip_width_min_mm")
    val fingertipWidthMaxMm: Double = table.getDouble("fingertip_width_max_mm")
}
