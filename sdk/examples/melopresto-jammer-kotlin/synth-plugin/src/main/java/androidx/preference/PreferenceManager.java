// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package androidx.preference;

import android.content.Context;
import android.content.SharedPreferences;

/**
 * The one member of the AndroidX Preference library that the AAP library
 * calls in a plug-in's service process
 * (org.androidaudioplugin.hosting.AudioPluginMidiSettings reads its MIDI
 * settings with getDefaultSharedPreferences). The AndroidX library is not in
 * this machine's Gradle cache; without this class the service process aborts
 * on its first call (measured on the emulator, 2026-11-24). It returns the
 * same preferences file the AndroidX method returns, through the platform's
 * own method.
 */
public final class PreferenceManager {
    private PreferenceManager() {
    }

    @SuppressWarnings("deprecation")
    public static SharedPreferences getDefaultSharedPreferences(Context context) {
        return android.preference.PreferenceManager.getDefaultSharedPreferences(context);
    }
}
