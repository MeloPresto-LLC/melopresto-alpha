// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.synth;

import android.content.Intent;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Process;
import android.util.Log;

import org.androidaudioplugin.AudioPluginService;

/**
 * MeloPresto Synth's AAP (Audio Plugins For Android) service: the AAP
 * library's service, which also frees every plug-in instance when its last
 * client is gone. The library destroys an instance only when its host asks;
 * a host whose process dies without asking (MeloPresto Jammer killed while a
 * note sounds) leaves its instance in {@code :synth}, holding a place under
 * the plug-in's cap, until the cap refuses MeloPresto Jammer's own.
 *
 * The AAP library also keeps its own side of such an instance (its
 * extension worker thread, polling for ever, and about 1.9 MB measured on
 * the emulator), which nothing outside the library can end. So when the
 * last client unbinds and instances it left behind were released here, the
 * {@code :synth} process ends itself once the unbind is answered: no client
 * is bound, and the next bind starts a fresh process (a cold start). A last
 * unbind that left nothing behind (MeloPresto Jammer closing its synthesizer)
 * keeps the process.
 *
 * A bind that arrives before the posted end runs would lose its process. The
 * end runs on the main thread after every message already queued there, and
 * the system delivers a service's creation and binds to that thread too: so a
 * bind that arrived while the instances were being released (which can take
 * up to five seconds) is handled first, and the end, seeing it, is called off.
 * What is left is a bind that arrives in the instant between the post and the
 * end; its client sees the service disconnect, and MeloPresto Jammer goes back
 * to its built-in synthesizer until MeloPresto Synth is chosen again.
 */
public final class MeloPrestoSynthService extends AudioPluginService {
    private static final String TAG = "MeloPrestoSynth";

    /** Releases every instance the native library serves (libmelopresto_synth_aap.so, loaded by LibraryTextProvider). */
    private static native int nativeReleaseAll();

    /** Counts the service's creations and binds in this process (main thread only). */
    private static int bindsAndCreations;

    @Override
    public void onCreate() {
        bindsAndCreations++;
        super.onCreate();
    }

    @Override
    public IBinder onBind(Intent intent) {
        bindsAndCreations++;
        return super.onBind(intent);
    }

    @Override
    public void onRebind(Intent intent) {
        bindsAndCreations++;
        super.onRebind(intent);
    }

    @Override
    public boolean onUnbind(Intent intent) {
        boolean rebind = super.onUnbind(intent);
        int released = nativeReleaseAll();
        Log.i(TAG, "service: the last client unbound; " + released + " instances left by it were released");
        if (released > 0) {
            Log.i(TAG, "service: the AAP library's side of those instances cannot be ended from here; :synth ends itself");
            int seen = bindsAndCreations;
            new Handler(Looper.getMainLooper()).post(() -> {
                if (bindsAndCreations != seen) {
                    Log.i(TAG, "service: a client bound again before :synth ended; it keeps running");
                    return;
                }
                Process.killProcess(Process.myPid());
            });
        }
        return rebind;
    }
}
