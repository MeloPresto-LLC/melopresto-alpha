// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Context

/** Release builds intentionally contain no other wait for a plug-in app's answer than [SynthScreenRedraw.WaitMillis]. */
@Suppress("UNUSED_PARAMETER")
internal fun debugSynthScreenWaitMillis(context: Context): Long? = null
