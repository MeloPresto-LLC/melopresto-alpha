// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.media.AudioManager

/** What a change of the audio focus does to a hosted synthesizer. */
internal enum class HostedFocus {
    /** It sounds. */
    Held,
    /** It is silent and its notes are ended. */
    NotHeld,
    /** Nothing changes. */
    NoChange,
}

/**
 * The hosted synthesizer's audio focus after Android reports [change], one of
 * the `AudioManager.AUDIOFOCUS_*` codes. A gain gives the sound back. A loss,
 * lasting or transient, takes it: the synthesizer is silent and its notes are
 * ended. A request only to lower the level (another app's short sound, such
 * as a notification's) changes nothing: the synthesizer goes on sounding at
 * its full level and keeps its held notes, and the screen says nothing. A jammer is an instrument being played, not a
 * media player. (Android does not lower this stream either: it does not duck
 * an AAudio stream, measured on the API 36 emulator.) Any other code changes
 * nothing.
 */
internal fun hostedFocusAfter(change: Int): HostedFocus = when (change) {
    AudioManager.AUDIOFOCUS_GAIN -> HostedFocus.Held
    AudioManager.AUDIOFOCUS_LOSS, AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> HostedFocus.NotHeld
    else -> HostedFocus.NoChange
}
