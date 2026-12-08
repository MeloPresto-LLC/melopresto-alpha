// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.app.Activity
import android.content.Context

private const val SynthScreenWaitExtra = "org.melopresto.jammer.DEBUG_SYNTH_SCREEN_WAIT_MS"

/**
 * A debug build started with the extra `org.melopresto.jammer.DEBUG_SYNTH_SCREEN_WAIT_MS` (a whole number of
 * milliseconds) waits that long, in place of [SynthScreenRedraw.WaitMillis], for a plug-in app to answer a size
 * asked for, so that an emulator check can make the wait run out with an app that does answer. A release build has
 * no such wait.
 */
internal fun debugSynthScreenWaitMillis(context: Context): Long? =
    (context as? Activity)?.intent?.getStringExtra(SynthScreenWaitExtra)?.toLongOrNull()?.takeIf { it >= 0 }
