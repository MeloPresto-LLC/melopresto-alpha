// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

/** Release builds always read the physical sensor. */
internal fun suppressLiveMotionForDebug(): Boolean = false
