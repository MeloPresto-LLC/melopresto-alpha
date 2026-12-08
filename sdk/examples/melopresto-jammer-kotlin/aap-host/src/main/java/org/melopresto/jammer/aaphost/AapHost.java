// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.aaphost;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.util.Log;
import android.os.IBinder;

import org.androidaudioplugin.PluginInformation;
import org.androidaudioplugin.PluginServiceInformation;
import org.androidaudioplugin.PortInformation;
import org.androidaudioplugin.hosting.AudioPluginClientBase;
import org.androidaudioplugin.hosting.AudioPluginHostHelper;
import org.androidaudioplugin.hosting.NativeRemotePluginInstance;
import org.androidaudioplugin.hosting.PluginServiceConnection;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

import kotlin.coroutines.Continuation;
import kotlin.coroutines.CoroutineContext;
import kotlin.coroutines.EmptyCoroutineContext;
import kotlin.coroutines.intrinsics.IntrinsicsKt;

/**
 * MeloPresto Jammer's wrapper of the AAP (Audio Plugins For Android) host
 * library. AAP makes each synthesizer its own installed app, which a host
 * calls across processes.
 *
 * This class is the only code in MeloPresto Jammer that names an AAP class.
 * It carries: it lists what is installed, binds, hands over the UMP
 * (Universal MIDI Packet) words it is given, and returns the audio the
 * plug-in renders. It forms no MIDI message and decides nothing about pitch.
 * Every type in its public interface is a Java or Android type.
 */
public final class AapHost implements AutoCloseable {
    /** The room the host library is asked to keep for one block's UMP words, in bytes. */
    private static final int EVENT_BYTES = 8192;
    private static final long CONNECT_SECONDS = 30;

    /** One installed AAP plug-in, as the host library lists it. */
    public static final class Plugin {
        public final String packageName;
        public final String pluginId;
        public final String displayName;
        public final String category;
        /** Whether the plug-in states an input port that takes UMP. */
        public final boolean hasMidi2Port;
        /** Whether the plug-in states a screen of its own that a host can show (its AAP metadata's view factory). */
        public final boolean hasScreen;

        Plugin(String packageName, String pluginId, String displayName, String category, boolean hasMidi2Port,
               boolean hasScreen) {
            this.packageName = packageName;
            this.pluginId = pluginId;
            this.displayName = displayName;
            this.category = category;
            this.hasMidi2Port = hasMidi2Port;
            this.hasScreen = hasScreen;
        }
    }

    /** Told, on a thread of the host library, that the connection to a plug-in app is ending. */
    public interface EndListener {
        void onConnectionEnding(String packageName);
    }

    private final Context context;
    private final AudioPluginClientBase client;
    /** The open instances; also the lock for {@link #users}. */
    private final List<Instance> instances = new ArrayList<>();
    /**
     * For each plug-in package, how many users its service connection has: the
     * open instances and the opens still under way. When the count of a
     * package falls to nothing its service is disconnected, so that no
     * plug-in app stays bound for a synthesizer that is not playing; while
     * it is above nothing the connection is never disconnected from here.
     */
    private final Map<String, Integer> users = new HashMap<>();
    private volatile EndListener endListener;

    /** Loads the host library. Throws when this device cannot load it. */
    public AapHost(Context context) {
        this.context = context.getApplicationContext();
        System.loadLibrary("androidaudioplugin");
        client = new AudioPluginClientBase(this.context);
        client.getOnDisconnectingListeners().add(connection -> {
            String packageName = connection.getServiceInfo().getPackageName();
            synchronized (instances) {
                for (Instance instance : instances) {
                    if (instance.packageName.equals(packageName)) {
                        instance.ended = true;
                    }
                }
            }
            EndListener listener = endListener;
            if (listener != null) {
                listener.onConnectionEnding(packageName);
            }
            return kotlin.Unit.INSTANCE;
        });
    }

    public void setEndListener(EndListener listener) {
        endListener = listener;
    }

    /** Every installed AAP plug-in, in the host library's order. */
    public static List<Plugin> plugins(Context context) {
        List<Plugin> found = new ArrayList<>();
        for (PluginServiceInformation service : installedServices(context)) {
            for (PluginInformation plugin : service.getPlugins()) {
                boolean midi2 = false;
                for (PortInformation port : plugin.getPorts()) {
                    if (port.getDirection() == PortInformation.PORT_DIRECTION_INPUT
                            && port.getContent() == PortInformation.PORT_CONTENT_TYPE_MIDI2) {
                        midi2 = true;
                    }
                }
                String screen = plugin.getUiViewFactory();
                found.add(new Plugin(service.getPackageName(), plugin.getPluginId(), plugin.getDisplayName(),
                        plugin.getCategory(), midi2, screen != null && !screen.isEmpty()));
            }
        }
        return found;
    }

    /** Read metadata even when Android has put the installed app to sleep; never bind here. */
    private static List<PluginServiceInformation> installedServices(Context context) {
        List<PluginServiceInformation> found = new ArrayList<>();
        int flags = PackageManager.GET_META_DATA | PackageManager.MATCH_DISABLED_COMPONENTS
                | PackageManager.MATCH_DISABLED_UNTIL_USED_COMPONENTS;
        for (ResolveInfo entry : context.getPackageManager().queryIntentServices(
                new Intent("org.androidaudioplugin.AudioPluginService.V4"), flags)) {
            var parsed = AudioPluginHostHelper.createAudioPluginServiceInformationWithDiagnostics(context, entry.serviceInfo);
            if (parsed.getService() != null) found.add(parsed.getService());
            else Log.w("JammerAapDiscovery", "Cannot read plug-in metadata for "
                    + entry.serviceInfo.packageName + ": " + parsed.getDiagnostics());
        }
        return found;
    }

    /**
     * Binds to the plug-in's app, makes one instance and starts it. Blocks
     * for as long as the bind takes, so it is called away from the main
     * thread. {@code presetIndex} chooses one of the plug-in's own presets
     * before the instance starts; a negative index leaves the sound the
     * plug-in loads.
     */
    public Instance open(String packageName, String pluginId, int sampleRate, int blockFrames, int presetIndex)
            throws Exception {
        PluginInformation information = null;
        for (PluginServiceInformation service : AudioPluginHostHelper.queryAudioPluginServices(context, null)) {
            if (!service.getPackageName().equals(packageName)) {
                continue;
            }
            for (PluginInformation plugin : service.getPlugins()) {
                if (plugin.getPluginId().equals(pluginId)) {
                    information = plugin;
                }
            }
        }
        if (information == null) {
            throw new IllegalStateException("no installed AAP plug-in " + pluginId + " in " + packageName);
        }
        // This open is a user of the package's connection from before it connects until its
        // instance closes, or until it fails.
        synchronized (instances) {
            users.merge(packageName, 1, Integer::sum);
        }
        NativeRemotePluginInstance remote = null;
        try {
            IBinder binder = connect(packageName);
            remote = client.instantiateNativePlugin(information);
            if (remote.getInstanceId() < 0) {
                throw new IllegalStateException("the plug-in app returned no instance");
            }
            return start(packageName, binder, remote, sampleRate, blockFrames, presetIndex);
        } catch (Throwable error) {
            if (remote != null) {
                try {
                    remote.destroy();
                } catch (Throwable ignored) {
                    // the first error is the one to report
                }
            }
            releaseUser(packageName);
            throw error;
        }
    }

    /** One user of the package's connection is gone; the last one disconnects the plug-in's service. */
    private void releaseUser(String packageName) {
        synchronized (instances) {
            int left = users.merge(packageName, -1, Integer::sum);
            if (left <= 0) {
                users.remove(packageName);
                try {
                    client.disconnectPluginService(packageName);
                } catch (Throwable ignored) {
                    // the library had already dropped a connection whose app has gone
                }
            }
        }
    }

    /** Prepares the new instance, chooses its preset and starts it. */
    private Instance start(String packageName, IBinder binder, NativeRemotePluginInstance remote, int sampleRate,
                           int blockFrames, int presetIndex) {
        int left = -1;
        int right = -1;
        for (int i = 0, n = remote.getPortCount(); i < n; i++) {
            PortInformation port = remote.getPort(i);
            if (port.getDirection() == PortInformation.PORT_DIRECTION_OUTPUT
                    && port.getContent() == PortInformation.PORT_CONTENT_TYPE_AUDIO) {
                if (left < 0) {
                    left = i;
                } else if (right < 0) {
                    right = i;
                }
            }
        }
        if (left < 0) {
            throw new IllegalStateException("the plug-in has no audio output port");
        }
        remote.prepare(blockFrames, sampleRate, EVENT_BYTES);
        int presetCount = remote.getPresetCount();
        String[] presetNames = new String[Math.max(presetCount, 0)];
        for (int i = 0; i < presetNames.length; i++) {
            presetNames[i] = remote.getPresetName(i);
        }
        if (presetIndex >= 0) {
            if (presetIndex >= presetNames.length) {
                throw new IllegalStateException("the plug-in has no preset " + presetIndex);
            }
            remote.setCurrentPresetIndex(presetIndex);
        }
        remote.activate();
        Instance instance = new Instance(packageName, binder, remote, left, right < 0 ? left : right, sampleRate,
                blockFrames, presetNames);
        synchronized (instances) {
            instances.add(instance);
        }
        return instance;
    }

    /** Ends every instance and every connection. */
    @Override
    public void close() {
        List<Instance> open;
        synchronized (instances) {
            open = new ArrayList<>(instances);
        }
        for (Instance instance : open) {
            instance.close();
        }
        endListener = null;
        try {
            client.dispose();
        } catch (Throwable ignored) {
            // nothing more can be released
        }
    }

    /**
     * Calls the library's suspending connect function from plain Java and
     * waits for it. Returns the binder of the plug-in's service, by which an
     * instance asks each block whether the plug-in app is still there.
     */
    @SuppressWarnings({"unchecked", "rawtypes"})
    private IBinder connect(String packageName) throws Exception {
        final CountDownLatch latch = new CountDownLatch(1);
        final Object[] holder = new Object[1];
        Continuation continuation = new Continuation<Object>() {
            @Override
            public CoroutineContext getContext() {
                return EmptyCoroutineContext.INSTANCE;
            }

            @Override
            public void resumeWith(Object value) {
                holder[0] = value;
                latch.countDown();
            }
        };
        Object value = client.connectToPluginService(packageName, continuation);
        if (value == IntrinsicsKt.getCOROUTINE_SUSPENDED()) {
            if (!latch.await(CONNECT_SECONDS, TimeUnit.SECONDS)) {
                throw new IllegalStateException("no connection to " + packageName + " after " + CONNECT_SECONDS + " seconds");
            }
            value = holder[0];
        }
        if (value != null && value.getClass().getName().equals("kotlin.Result$Failure")) {
            Throwable cause = (Throwable) value.getClass().getField("exception").get(value);
            throw cause instanceof Exception ? (Exception) cause : new IllegalStateException(cause);
        }
        if (!(value instanceof PluginServiceConnection)) {
            throw new IllegalStateException("the host library returned no connection to " + packageName);
        }
        return ((PluginServiceConnection) value).getBinder();
    }

    /**
     * One running instance of a plug-in. {@link #addUmp} and {@link #process}
     * are called from one thread, the one that plays the audio.
     */
    public final class Instance implements AutoCloseable {
        final String packageName;
        private final IBinder binder;
        private final NativeRemotePluginInstance remote;
        private final int leftPort;
        private final int rightPort;
        private final int blockFrames;
        private final long blockNanoseconds;
        private final String[] presetNames;
        private final ByteBuffer events = ByteBuffer.allocateDirect(EVENT_BYTES).order(ByteOrder.nativeOrder());
        private final IntBuffer eventWords = events.asIntBuffer();
        private final ByteBuffer audio;
        private final FloatBuffer audioFloats;
        /** The first channel of the block before, to tell a block the library only still holds. */
        private final float[] before;
        /** Set by the library's notice that the plug-in app's connection is ending. */
        volatile boolean ended;
        private boolean closed;

        Instance(String packageName, IBinder binder, NativeRemotePluginInstance remote, int leftPort, int rightPort,
                 int sampleRate, int blockFrames, String[] presetNames) {
            this.packageName = packageName;
            this.binder = binder;
            this.remote = remote;
            this.leftPort = leftPort;
            this.rightPort = rightPort;
            this.blockFrames = blockFrames;
            this.blockNanoseconds = 1_000_000_000L * blockFrames / sampleRate;
            this.presetNames = presetNames;
            this.audio = ByteBuffer.allocateDirect(blockFrames * 4).order(ByteOrder.nativeOrder());
            this.audioFloats = audio.asFloatBuffer();
            this.before = new float[blockFrames];
        }

        /** The plug-in app's package, its plug-in identifier and this instance's identifier there: what its screen is addressed by. */
        public String packageName() {
            return packageName;
        }

        public String pluginId() {
            return remote.getPluginId();
        }

        public int instanceId() {
            return remote.getInstanceId();
        }

        /** The names of the plug-in's own presets, in its order. */
        public String[] presetNames() {
            return presetNames.clone();
        }

        /** The most UMP words one call of {@link #addUmp} takes. */
        public int umpCapacityWords() {
            return EVENT_BYTES / 4;
        }

        /**
         * Hands the plug-in {@code count} UMP words for its next block, in
         * order. A failure of the host library here ends the instance, as a
         * failure in {@link #process} does; it is never thrown to the caller.
         */
        public void addUmp(int[] words, int offset, int count) {
            if (ended || count <= 0) {
                return;
            }
            try {
                eventWords.clear();
                eventWords.put(words, offset, count);
                remote.addEventUmpInput(events, count * 4);
            } catch (Throwable error) {
                ended = true;
            }
        }

        /**
         * Renders one block into {@code left} and {@code right}. Returns
         * false, and fills both with silence, once the plug-in app's
         * connection has ended: the host library's own buffer then keeps the
         * last block it held, which must not be played.
         */
        public boolean process(float[] left, float[] right) {
            if (!ended) {
                try {
                    remote.process(blockFrames, blockNanoseconds);
                    if (!ended && !"ERROR".equals(String.valueOf(remote.getState()))) {
                        read(leftPort, left);
                        // The library's notice that the plug-in app has gone can come a block
                        // late (measured: one block in about half of the stops), and until
                        // then its buffer still holds the block before. A sounding block that
                        // is the block before, sample for sample, is therefore checked with
                        // one call into the plug-in app; a dead app fails it at once.
                        if (repeatsTheBlockBefore(left) && !binder.pingBinder()) {
                            ended = true;
                            Arrays.fill(left, 0, blockFrames, 0f);
                            Arrays.fill(right, 0, blockFrames, 0f);
                            return false;
                        }
                        if (rightPort == leftPort) {
                            System.arraycopy(left, 0, right, 0, blockFrames);
                        } else {
                            read(rightPort, right);
                        }
                        if (!ended) {
                            return true;
                        }
                    } else {
                        ended = true;
                    }
                } catch (Throwable error) {
                    ended = true;
                }
            }
            Arrays.fill(left, 0, blockFrames, 0f);
            Arrays.fill(right, 0, blockFrames, 0f);
            return false;
        }

        /** Whether {@code left} sounds and equals the block before; it is then kept as the block before. */
        private boolean repeatsTheBlockBefore(float[] left) {
            boolean same = true;
            boolean sounds = false;
            for (int i = 0; i < blockFrames; i++) {
                float sample = left[i];
                if (sample != before[i]) {
                    same = false;
                    before[i] = sample;
                }
                if (sample != 0f) {
                    sounds = true;
                }
            }
            return same && sounds;
        }

        private void read(int port, float[] into) {
            audio.clear();
            remote.getPortBuffer(port, audio, blockFrames * 4);
            audioFloats.clear();
            audioFloats.get(into, 0, blockFrames);
        }

        /** Whether the plug-in app's connection has ended. */
        public boolean ended() {
            return ended;
        }

        /**
         * Stops and destroys the instance. When it was the last user of its
         * package's connection, the plug-in's service is disconnected.
         */
        @Override
        public void close() {
            synchronized (instances) {
                if (closed) {
                    return;
                }
                closed = true;
                instances.remove(this);
            }
            if (!ended) {
                try {
                    remote.deactivate();
                } catch (Throwable ignored) {
                    // the instance is destroyed next in any case
                }
            }
            try {
                remote.destroy();
            } catch (Throwable ignored) {
                // a plug-in app that has gone cannot be told
            }
            releaseUser(packageName);
        }
    }
}
