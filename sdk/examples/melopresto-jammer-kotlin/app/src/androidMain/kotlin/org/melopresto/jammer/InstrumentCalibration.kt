// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView

/** The player's fit, with the Android display scale and preference storage. */
data class InstrumentCalibration(val pxPerMm: Double, val fingerWidthMm: Double, val mirrored: Boolean, val measured: Boolean) {
    init {
        require(pxPerMm.isFinite() && pxPerMm in 0.5..40.0 && fingerWidthMm.isFinite() && fingerWidthMm in UniversalDefaults.fingertipWidthMinMm..UniversalDefaults.fingertipWidthMaxMm)
    }

    fun save(context: Context) {
        context.getSharedPreferences("instrument-calibration", Context.MODE_PRIVATE).edit()
            .putFloat("finger_width_mm", fingerWidthMm.toFloat())
            .putBoolean("mirrored", mirrored)
            .putBoolean("measured", measured)
            .apply()
    }

    companion object {
        /** Pixels per millimetre of the display metrics, falling back to logical density. */
        fun reportedPxPerMm(xdpi: Float, density: Float): Double =
            (xdpi.toDouble() / 25.4).takeIf { it.isFinite() && it in 0.5..40.0 }
                ?: (density * 160.0 / 25.4)

        fun load(context: Context): InstrumentCalibration {
            val preferences = context.getSharedPreferences("instrument-calibration", Context.MODE_PRIVATE)
            val metrics = context.resources.displayMetrics
            val reported = reportedPxPerMm(metrics.xdpi, metrics.density)
            val standard = UniversalDefaults.fingertipWidthMm
            return runCatching {
                InstrumentCalibration(
                    reported,
                    preferences.getFloat("finger_width_mm", standard.toFloat()).toDouble(),
                    preferences.getBoolean("mirrored", false),
                    preferences.getBoolean("measured", false),
                )
            }.getOrElse { InstrumentCalibration(reported, standard, false, false) }
        }
    }
}

/** Reloads the display-specific fit after a configuration or display change. */
@Composable
internal fun displayCalibrationKey(): Any {
    val configuration = LocalConfiguration.current
    return listOf(
        LocalView.current.display?.displayId,
        configuration.densityDpi,
        configuration.screenWidthDp,
        configuration.screenHeightDp,
        configuration.orientation,
    )
}
