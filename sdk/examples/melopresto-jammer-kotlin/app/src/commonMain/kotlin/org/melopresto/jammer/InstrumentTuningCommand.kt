// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

/** A prepared tuning shown by the instrument, independent of the application that supplied it. */
data class InstrumentTuningCommand(val index: Int, val label: String, val tuningJson: String)
