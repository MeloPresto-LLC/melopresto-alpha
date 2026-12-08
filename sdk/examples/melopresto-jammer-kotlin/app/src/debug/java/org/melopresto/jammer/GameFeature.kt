// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import androidx.compose.runtime.Composable

internal object GameFeature {
    const val available = false
    const val standalone = false
    const val title = ""

    @Composable
    fun Screen(audio: JammerAudioEngine?, onBack: () -> Unit) = Unit
}
