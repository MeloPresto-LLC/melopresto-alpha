// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.conformance.aapmeasure;

import android.content.Context;
import android.util.Log;

import org.androidaudioplugin.ExtensionInformation;
import org.androidaudioplugin.PluginInformation;
import org.androidaudioplugin.PluginServiceInformation;
import org.androidaudioplugin.PortInformation;
import org.androidaudioplugin.hosting.AudioPluginClientBase;
import org.androidaudioplugin.hosting.AudioPluginHostHelper;
import org.androidaudioplugin.hosting.NativeRemotePluginInstance;
import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.FileWriter;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.MappedByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.LockSupport;

import kotlin.coroutines.Continuation;
import kotlin.coroutines.CoroutineContext;
import kotlin.coroutines.EmptyCoroutineContext;
import kotlin.coroutines.intrinsics.IntrinsicsKt;

/**
 * Replays one measurement plan against installed AAP (Audio Plugins For
 * Android) plug-ins and records what each plug-in returns.
 *
 * The runner decides nothing about pitch: the plan holds ready-made UMP
 * (Universal MIDI Packet) words and the audio blocks at which to hand them
 * over. For each case the runner writes the plug-in's first audio output
 * channel as 32-bit floats, the start and end time of every process call,
 * and the time each event was submitted.
 */
final class PlanRunner {
    private static final String TAG = "AapMeasure";
    private static final int CONTROL_BYTES = 8192;

    private final Context context;
    private final String planName;
    private final File outDir;
    private final Set<String> connected = new HashSet<>();
    private AudioPluginClientBase client;
    /** Set by the library's own notice that a plug-in service's connection is ending. */
    private volatile long disconnectNoticeNs;
    private FileWriter logFile;

    PlanRunner(Context context, String planName) {
        this.context = context;
        this.planName = planName;
        this.outDir = new File(new File(context.getFilesDir(), "out"), planName);
    }

    void run() {
        try {
            outDir.mkdirs();
            logFile = new FileWriter(new File(outDir, "host.log"), true);
            log("plan " + planName + " starting");
            File planFile = new File(new File(context.getFilesDir(), "plans"), planName + ".json");
            JSONObject plan = new JSONObject(new String(Files.readAllBytes(planFile.toPath()), StandardCharsets.UTF_8));
            System.loadLibrary("androidaudioplugin");
            client = new AudioPluginClientBase(context);
            client.getOnDisconnectingListeners().add(connection -> {
                disconnectNoticeNs = System.nanoTime();
                log("the library reports the connection to " + connection.getServiceInfo().getPackageName() + " is ending");
                return kotlin.Unit.INSTANCE;
            });
            writeText("discovery.json", discover().toString(1));
            int sampleRate = plan.getInt("sample_rate");
            int blockFrames = plan.getInt("block_frames");
            JSONArray cases = plan.getJSONArray("cases");
            for (int i = 0; i < cases.length(); i++) {
                JSONObject spec = cases.getJSONObject(i);
                JSONObject result = runCase(spec, sampleRate, blockFrames);
                writeText(spec.getString("name") + ".json", result.toString(1));
            }
            for (String packageName : connected) {
                try {
                    client.disconnectPluginService(packageName);
                } catch (Throwable error) {
                    log("disconnect " + packageName + ": " + error);
                }
            }
            log("plan " + planName + " finished");
            writeText("done", "finished\n");
        } catch (Throwable error) {
            log("plan failed: " + Log.getStackTraceString(error));
            try {
                writeText("done", "failed: " + error + "\n");
            } catch (Throwable ignored) {
                // nothing more can be recorded
            }
        }
    }

    /** What the host library reports about every installed plug-in service. */
    private JSONObject discover() throws Exception {
        JSONArray services = new JSONArray();
        for (PluginServiceInformation service : AudioPluginHostHelper.queryAudioPluginServices(context, null)) {
            JSONObject entry = new JSONObject();
            entry.put("label", service.getLabel());
            entry.put("package", service.getPackageName());
            entry.put("class", service.getClassName());
            entry.put("extensions", new JSONArray(service.getExtensions()));
            JSONArray plugins = new JSONArray();
            for (PluginInformation plugin : service.getPlugins()) {
                JSONObject p = new JSONObject();
                p.put("display_name", plugin.getDisplayName());
                p.put("plugin_id", plugin.getPluginId());
                p.put("version", plugin.getVersion());
                p.put("category", plugin.getCategory());
                p.put("developer", plugin.getDeveloper());
                JSONArray extensions = new JSONArray();
                for (ExtensionInformation extension : plugin.getExtensions()) {
                    extensions.put(new JSONObject().put("uri", extension.getUri()).put("required", extension.getRequired()));
                }
                p.put("extensions", extensions);
                p.put("declared_ports", ports(plugin.getPorts()));
                p.put("declared_parameter_count", plugin.getParameters().size());
                plugins.put(p);
            }
            entry.put("plugins", plugins);
            services.put(entry);
        }
        log("discovered " + services.length() + " plug-in services");
        return new JSONObject().put("services", services);
    }

    private static JSONArray ports(Iterable<PortInformation> list) throws Exception {
        JSONArray out = new JSONArray();
        for (PortInformation port : list) {
            out.put(new JSONObject().put("index", port.getIndex()).put("name", port.getName())
                    .put("direction", port.getDirection()).put("content", port.getContent()));
        }
        return out;
    }

    private JSONObject runCase(JSONObject spec, int sampleRate, int blockFrames) throws Exception {
        String name = spec.getString("name");
        String packageName = spec.getString("package");
        boolean realtime = "realtime".equals(spec.optString("mode", "offline"));
        int blocks = spec.getInt("duration_blocks");
        int markerBlock = spec.optInt("marker_block", -1);
        JSONObject result = new JSONObject();
        result.put("name", name).put("package", packageName).put("mode", realtime ? "realtime" : "offline");
        result.put("sample_rate", sampleRate).put("block_frames", blockFrames).put("duration_blocks", blocks);
        String phase = "find";
        NativeRemotePluginInstance instance = null;
        log("case " + name + " starting");
        writeText(name + ".started", "started\n");
        try {
            PluginInformation info = findPlugin(packageName, spec.optString("plugin_id", ""));
            result.put("plugin_id", info.getPluginId()).put("display_name", info.getDisplayName())
                    .put("version", info.getVersion());
            phase = "connect";
            long t = System.nanoTime();
            // The library returns its present connection if it has one, and
            // drops a connection by itself when the plug-in's process ends.
            connect(packageName);
            connected.add(packageName);
            result.put("connect_ms", (System.nanoTime() - t) / 1e6);
            phase = "instantiate";
            t = System.nanoTime();
            instance = client.instantiateNativePlugin(info);
            result.put("instantiate_ms", (System.nanoTime() - t) / 1e6).put("instance_id", instance.getInstanceId());
            if (instance.getInstanceId() < 0) {
                throw new IllegalStateException("the plug-in service returned no instance");
            }
            int audioOut = -1;
            JSONArray portList = new JSONArray();
            for (int i = 0, n = instance.getPortCount(); i < n; i++) {
                PortInformation port = instance.getPort(i);
                portList.put(new JSONObject().put("index", i).put("name", port.getName())
                        .put("direction", port.getDirection()).put("content", port.getContent()));
                if (audioOut < 0 && port.getDirection() == PortInformation.PORT_DIRECTION_OUTPUT
                        && port.getContent() == PortInformation.PORT_CONTENT_TYPE_AUDIO) {
                    audioOut = i;
                }
            }
            result.put("ports", portList).put("audio_out_port", audioOut);
            if (audioOut < 0) {
                throw new IllegalStateException("the plug-in has no audio output port");
            }
            phase = "prepare";
            t = System.nanoTime();
            instance.prepare(blockFrames, sampleRate, CONTROL_BYTES);
            result.put("prepare_ms", (System.nanoTime() - t) / 1e6);
            result.put("state_after_prepare", String.valueOf(instance.getState()));
            if (spec.optBoolean("list_presets", false)) {
                phase = "list presets";
                JSONArray presets = new JSONArray();
                for (int i = 0, n = instance.getPresetCount(); i < n; i++) {
                    presets.put(instance.getPresetName(i));
                }
                result.put("presets", presets);
            }
            if (spec.has("preset_index")) {
                phase = "choose preset";
                instance.setCurrentPresetIndex(spec.getInt("preset_index"));
                result.put("preset_index", spec.getInt("preset_index"))
                        .put("preset_name", instance.getPresetName(spec.getInt("preset_index")));
            }
            phase = "activate";
            t = System.nanoTime();
            instance.activate();
            result.put("activate_ms", (System.nanoTime() - t) / 1e6);
            result.put("state_after_activate", String.valueOf(instance.getState()));
            result.put("midi_mapping_policy", instance.getMidiMappingPolicy());
            // Real time for a new instance to finish what it starts in the background; not recorded.
            int settleBlocks = spec.optInt("settle_blocks", 0);
            long settlePeriod = 1_000_000_000L * blockFrames / sampleRate;
            long settleOrigin = System.nanoTime();
            for (int block = 0; block < settleBlocks; block++) {
                sleepUntil(settleOrigin + block * settlePeriod);
                instance.process(blockFrames, settlePeriod);
            }
            phase = "process";
            process(spec, name, instance, audioOut, sampleRate, blockFrames, blocks, realtime, markerBlock, result);
            result.put("state_after_process", String.valueOf(instance.getState()));
            phase = "deactivate";
            instance.deactivate();
            phase = "destroy";
            instance.destroy();
            instance = null;
            result.put("completed", true);
        } catch (Throwable error) {
            log("case " + name + " failed in " + phase + ": " + Log.getStackTraceString(error));
            result.put("completed", false).put("failed_phase", phase).put("error", String.valueOf(error));
        }
        if (!result.optBoolean("completed") || "ERROR".equals(result.optString("state_after_process"))) {
            // Drop the connection so that the next case binds afresh.
            try {
                if (instance != null) {
                    instance.destroy();
                }
            } catch (Throwable error) {
                log("destroy after failure: " + error);
            }
            try {
                client.disconnectPluginService(packageName);
            } catch (Throwable error) {
                log("disconnect after failure: " + error);
            }
            connected.remove(packageName);
        }
        log("case " + name + " done: " + result.optBoolean("completed"));
        return result;
    }

    private void process(JSONObject spec, String name, NativeRemotePluginInstance instance, int audioOut,
                         int sampleRate, int blockFrames, int blocks, boolean realtime, int markerBlock,
                         JSONObject result) throws Exception {
        JSONArray events = spec.getJSONArray("events");
        int eventCount = events.length();
        int[] eventBlock = new int[eventCount];
        double[] eventPhase = new double[eventCount];
        int[][] eventWords = new int[eventCount][];
        for (int i = 0; i < eventCount; i++) {
            JSONObject event = events.getJSONObject(i);
            eventBlock[i] = event.getInt("block");
            eventPhase[i] = event.optDouble("phase", 1.0);
            JSONArray words = event.getJSONArray("words");
            eventWords[i] = new int[words.length()];
            for (int w = 0; w < words.length(); w++) {
                eventWords[i][w] = (int) words.getLong(w);
            }
        }
        long[] submitNs = new long[eventCount];
        long[] startNs = new long[blocks];
        long[] endNs = new long[blocks];
        int blockBytes = blockFrames * 4;
        ByteBuffer scratch = ByteBuffer.allocateDirect(blockBytes).order(ByteOrder.nativeOrder());
        ByteBuffer umps = ByteBuffer.allocateDirect(CONTROL_BYTES).order(ByteOrder.nativeOrder());
        int firstErrorBlock = -1;
        int disconnectNoticeBlock = -1;
        disconnectNoticeNs = 0;
        long period = 1_000_000_000L * blockFrames / sampleRate;
        try (RandomAccessFile file = new RandomAccessFile(new File(outDir, name + ".f32"), "rw")) {
            file.setLength((long) blocks * blockBytes);
            MappedByteBuffer audio = file.getChannel().map(FileChannel.MapMode.READ_WRITE, 0, (long) blocks * blockBytes);
            if (realtime) {
                try {
                    android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO);
                } catch (Throwable error) {
                    log("thread priority not raised: " + error);
                }
            }
            int next = 0;
            long origin = System.nanoTime() + 50_000_000L;
            for (int block = 0; block < blocks; block++) {
                long due = origin + block * period;
                while (next < eventCount && eventBlock[next] <= block) {
                    if (realtime) {
                        sleepUntil(due - period + (long) (eventPhase[next] * period));
                    }
                    int[] words = eventWords[next];
                    for (int w = 0; w < words.length; w++) {
                        umps.putInt(w * 4, words[w]);
                    }
                    submitNs[next] = System.nanoTime();
                    instance.addEventUmpInput(umps, words.length * 4);
                    next++;
                }
                if (realtime) {
                    sleepUntil(due);
                }
                startNs[block] = System.nanoTime();
                instance.process(blockFrames, period);
                endNs[block] = System.nanoTime();
                scratch.clear();
                instance.getPortBuffer(audioOut, scratch, blockBytes);
                scratch.position(0).limit(blockBytes);
                audio.put(scratch);
                if (firstErrorBlock < 0 && "ERROR".equals(String.valueOf(instance.getState()))) {
                    firstErrorBlock = block;
                }
                if (disconnectNoticeBlock < 0 && disconnectNoticeNs != 0) {
                    disconnectNoticeBlock = block;
                }
                if (block == markerBlock) {
                    writeText(name + ".marker", "block " + block + "\n");
                }
            }
            audio.force();
        } finally {
            if (realtime) {
                try {
                    android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_DEFAULT);
                } catch (Throwable ignored) {
                    // the priority was never raised
                }
            }
        }
        ByteBuffer stamps = ByteBuffer.allocate(blocks * 16).order(ByteOrder.LITTLE_ENDIAN);
        for (int block = 0; block < blocks; block++) {
            stamps.putLong(startNs[block]).putLong(endNs[block]);
        }
        try (FileOutputStream out = new FileOutputStream(new File(outDir, name + ".blocks.bin"))) {
            out.write(stamps.array());
        }
        ByteBuffer submits = ByteBuffer.allocate(eventCount * 8).order(ByteOrder.LITTLE_ENDIAN);
        for (int i = 0; i < eventCount; i++) {
            submits.putLong(submitNs[i]);
        }
        try (FileOutputStream out = new FileOutputStream(new File(outDir, name + ".submits.bin"))) {
            out.write(submits.array());
        }
        result.put("first_error_block", firstErrorBlock).put("period_ns", period)
                .put("disconnect_notice_block", disconnectNoticeBlock);
    }

    private static void sleepUntil(long deadline) {
        long remaining;
        while ((remaining = deadline - System.nanoTime()) > 0) {
            LockSupport.parkNanos(remaining);
        }
    }

    /**
     * The plug-in a case measures: the one of identifier {@code pluginId} in the package, or, when the
     * case names none, the package's only plug-in. A package that holds more than one plug-in must be
     * told which.
     */
    private PluginInformation findPlugin(String packageName, String pluginId) {
        int listed = 0;
        PluginInformation only = null;
        for (PluginServiceInformation service : AudioPluginHostHelper.queryAudioPluginServices(context, null)) {
            if (!service.getPackageName().equals(packageName)) {
                continue;
            }
            for (PluginInformation plugin : service.getPlugins()) {
                if (plugin.getPluginId().equals(pluginId)) {
                    return plugin;
                }
                listed++;
                only = plugin;
            }
        }
        if (!pluginId.isEmpty()) {
            throw new IllegalStateException("no AAP plug-in " + pluginId + " found in " + packageName);
        }
        if (listed > 1) {
            throw new IllegalStateException(packageName + " holds more than one plug-in (" + listed + "); the case must name one (plugin_id)");
        }
        if (only == null) {
            throw new IllegalStateException("no AAP plug-in service found in " + packageName);
        }
        return only;
    }

    /** Calls the library's suspending connect function from plain Java and waits for it. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void connect(String packageName) throws Throwable {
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
            if (!latch.await(30, TimeUnit.SECONDS)) {
                throw new IllegalStateException("no connection to " + packageName + " after 30 seconds");
            }
            value = holder[0];
        }
        if (value != null && value.getClass().getName().equals("kotlin.Result$Failure")) {
            Object cause = value.getClass().getField("exception").get(value);
            throw (Throwable) cause;
        }
        log("connected to " + packageName);
    }

    private void writeText(String name, String text) throws Exception {
        try (FileWriter writer = new FileWriter(new File(outDir, name))) {
            writer.write(text);
        }
    }

    private void log(String message) {
        Log.i(TAG, message);
        try {
            logFile.write(System.currentTimeMillis() + " " + message + "\n");
            logFile.flush();
        } catch (Throwable ignored) {
            // the log file is a convenience; logcat has the same line
        }
    }
}
