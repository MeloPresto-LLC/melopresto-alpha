// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Intent

internal fun maybeStartJammerDebugBridge(intent: Intent, engine: JammerAudioEngine?) {
    // Release builds intentionally contain no debug bridge implementation.
}

internal fun stopJammerDebugBridge() {
    // Release builds intentionally contain no debug bridge implementation.
}
