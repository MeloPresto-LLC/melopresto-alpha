// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/** Android's current Kernel defaults supply the shared measurement bounds. */
internal fun fingertipWidthMm(a: TwoFingertipPress.Point, b: TwoFingertipPress.Point, pxPerMm: Double): Double? =
    fingertipWidthMm(a, b, pxPerMm, UniversalDefaults.fingertipWidthMinMm, UniversalDefaults.fingertipWidthMaxMm)
