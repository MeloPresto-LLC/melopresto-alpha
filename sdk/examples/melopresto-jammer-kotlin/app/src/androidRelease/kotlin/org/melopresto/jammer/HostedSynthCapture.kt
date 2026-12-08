// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Context
import android.content.Intent

/** Release builds intentionally state nothing about the synthesizer's screen. */
@Suppress("UNUSED_PARAMETER")
internal fun debugHostedScreenClosed(instanceId: Int) = Unit

@Suppress("UNUSED_PARAMETER")
internal fun debugHostedInstance(
    context: Context,
    intent: Intent?,
    plugin: HostedSynthPlugin,
    sampleRate: Int,
    blockFrames: Int,
    instance: HostedSynthInstance,
): HostedSynthInstance = instance // Release builds intentionally contain no recorder.

/** Release builds intentionally contain no recorder of what the hosted synthesizer queued for the output stream. */
internal fun debugHostedRingObserver(): ((Long, Int, Long) -> Unit)? = null

/** Release builds intentionally contain no recorder of what was played after MeloPresto Jammer's own gain. */
internal fun debugHostedSink(sink: HostedAudioSink): HostedAudioSink = sink
