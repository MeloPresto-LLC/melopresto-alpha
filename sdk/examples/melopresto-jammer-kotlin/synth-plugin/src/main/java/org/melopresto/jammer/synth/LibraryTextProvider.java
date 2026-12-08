// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.synth;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Hands the MeloPresto Sound library text, an asset of this app, to the
 * native library libmelopresto_synth_aap.so. Android creates a
 * ContentProvider before any Service of the same process, so the text is
 * there before the AAP service asks the library for an instance. The
 * provider serves no data.
 */
public final class LibraryTextProvider extends ContentProvider {
    private static final String TAG = "MeloPrestoSynth";
    private static final String LIBRARY_ASSET = "melo_sound_library.json";
    /** The plug-in's unique id in aap_metadata.xml (PLUGIN_UNIQUE_ID in the native library's metadata.rs). */
    static final String PLUGIN_ID = "urn:org.melopresto/synth";
    /**
     * The plug-in's MIDI mapping policy (MAPPING_POLICY in the native library's plugin.rs): Control
     * Changes and Assignable Controllers are its own. AAP 0.12.2's service answers a host's policy
     * question from this app's default preferences, under "<plug-in id>-midi-settings-flags"
     * (org.androidaudioplugin.hosting.AudioPluginMidiSettings), not from the plug-in's midi2 extension.
     */
    static final int MIDI_MAPPING_POLICY = 3;

    static native boolean nativeSetLibraryText(byte[] utf8);

    @Override
    public boolean onCreate() {
        @SuppressWarnings("deprecation")
        android.content.SharedPreferences preferences =
                android.preference.PreferenceManager.getDefaultSharedPreferences(getContext());
        // Written at every start of the process, on purpose: the native library decodes Control
        // Changes and Assignable Controllers itself (RPN 0, the MPE Configuration Message, CC 120
        // and CC 123), so no other value is valid for this plug-in, and a value changed by anything
        // else is put back before the service answers a host.
        preferences.edit().putInt(PLUGIN_ID + "-midi-settings-flags", MIDI_MAPPING_POLICY).apply();
        System.loadLibrary("melopresto_synth_aap");
        try (InputStream in = getContext().getAssets().open(LIBRARY_ASSET)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] chunk = new byte[16384];
            for (int n; (n = in.read(chunk)) > 0; ) {
                out.write(chunk, 0, n);
            }
            nativeSetLibraryText(out.toByteArray());
        } catch (IOException error) {
            Log.e(TAG, "the MeloPresto Sound library asset cannot be read", error);
        }
        return true;
    }

    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] args, String order) { return null; }
    @Override public String getType(Uri uri) { return null; }
    @Override public Uri insert(Uri uri, ContentValues values) { return null; }
    @Override public int delete(Uri uri, String selection, String[] args) { return 0; }
    @Override public int update(Uri uri, ContentValues values, String selection, String[] args) { return 0; }
}
