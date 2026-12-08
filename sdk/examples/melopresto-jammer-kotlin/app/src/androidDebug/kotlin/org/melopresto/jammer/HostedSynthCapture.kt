// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Context
import android.content.Intent
import android.util.Log
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.json.JSONObject

private const val HostedCaptureExtra = "org.melopresto.jammer.DEBUG_HOSTED_CAPTURE"
private const val HostedCaptureLogTag = "JammerHostedCapture"
private var hostedCaptureCount = 0
/** The folder and stem of the instance recorded last; the audio track that plays it records beside it. */
@Volatile private var latestHostedCapture: Pair<File, String>? = null

/**
 * A debug build started with the extra `org.melopresto.jammer.DEBUG_HOSTED_CAPTURE`
 * (a name) records, for each hosted synthesizer instance, what the automated
 * emulator check reads: every UMP (Universal MIDI Packet) word handed to the
 * plug-in with the block it was handed in, and the plug-in's first audio
 * channel as 32-bit floats, block after block as the plug-in returned it.
 * The files are in the app's private folder `files/hosted-capture/<name>/`.
 * For the latency measurement it also records, as little-endian 64-bit
 * words, the clock (`System.nanoTime()`) around each block's render
 * (`.blocks`: block, start, end) and at each hand-over of words (`.handover`:
 * block, time, word count); and see [debugHostedRingObserver] and [requestHostedHang].
 * Nothing is recorded without the extra, and a release build has no recorder.
 */
/** A debug build states when a synthesizer screen that was shown is closed, after it is closed, so that the emulator check can read the order against "instance closed". */
internal fun debugHostedScreenClosed(instanceId: Int) {
    Log.i(HostedCaptureLogTag, "screen of instance $instanceId closed")
}

internal fun debugHostedInstance(
    context: Context,
    intent: Intent?,
    plugin: HostedSynthPlugin,
    sampleRate: Int,
    blockFrames: Int,
    instance: HostedSynthInstance,
): HostedSynthInstance {
    val name = intent?.getStringExtra(HostedCaptureExtra)?.takeIf { it.matches(Regex("[A-Za-z0-9_-]{1,64}")) } ?: return instance
    return try {
        val folder = File(File(context.filesDir, "hosted-capture"), name).apply { mkdirs() }
        hostedCaptureCount += 1
        val stem = "%03d".format(hostedCaptureCount)
        File(folder, "$stem.json").writeText(
            JSONObject()
                .put("package", plugin.packageName).put("plugin_id", plugin.pluginId)
                .put("version_name", plugin.versionName).put("version_code", plugin.versionCode)
                .put("sample_rate", sampleRate).put("block_frames", blockFrames)
                .put("started_ms", System.currentTimeMillis())
                .toString(),
        )
        Log.i(HostedCaptureLogTag, "recording ${plugin.identity} as $name/$stem")
        latestHostedCapture = folder to stem
        RecordingInstance(instance, File(folder, stem), blockFrames)
    } catch (error: Exception) {
        Log.w(HostedCaptureLogTag, "no recording", error)
        instance
    }
}

private class RecordingInstance(
    private val inner: HostedSynthInstance,
    stem: File,
    private val blockFrames: Int,
) : HostedSynthInstance by inner {
    private val audio: OutputStream = BufferedOutputStream(FileOutputStream("$stem.f32"), 1 shl 16)
    private val words = File("$stem.words").bufferedWriter()
    private val blockTimes = LongRecords(File("$stem.blocks"), 3)
    private val handovers = LongRecords(File("$stem.handover"), 3)
    private val bytes = ByteBuffer.allocate(blockFrames * 4).order(ByteOrder.LITTLE_ENDIAN)
    private var block = 0L

    override fun addUmp(words: IntArray, offset: Int, count: Int) {
        handovers.write(block, System.nanoTime(), count.toLong())
        this.words.append(block.toString())
        for (index in offset until offset + count) {
            this.words.append(' ').append("%08X".format(words[index]))
        }
        this.words.append('\n')
        inner.addUmp(words, offset, count)
    }

    override fun process(left: FloatArray, right: FloatArray): Boolean {
        val started = System.nanoTime()
        val hang = pendingHostedHangMillis
        if (hang > 0) {
            pendingHostedHangMillis = 0
            Log.i(HostedCaptureLogTag, "block $block waits $hang ms, as a plug-in that does not answer")
            Thread.sleep(hang)
        }
        val alive = inner.process(left, right)
        blockTimes.write(block, started, System.nanoTime())
        bytes.clear()
        for (frame in 0 until blockFrames) bytes.putFloat(left[frame])
        audio.write(bytes.array())
        block += 1
        if (!alive || block % FlushBlocks == 0L) {
            if (!alive) words.append(block.toString()).append(" ENDED\n")
            audio.flush()
            words.flush()
            blockTimes.flush()
            handovers.flush()
        }
        return alive
    }

    override fun close() {
        runCatching { audio.close() }
        runCatching { words.close() }
        runCatching { blockTimes.close() }
        runCatching { handovers.close() }
        inner.close()
        Log.i(HostedCaptureLogTag, "instance closed")
    }

    private companion object {
        const val FlushBlocks = 64L
    }
}

/** Records of [width] little-endian 64-bit words. */
private class LongRecords(file: File, private val width: Int) {
    private val out = BufferedOutputStream(FileOutputStream(file), 1 shl 14)
    private val bytes = ByteBuffer.allocate(width * 8).order(ByteOrder.LITTLE_ENDIAN)

    fun write(vararg values: Long) {
        bytes.clear()
        for (index in 0 until width) bytes.putLong(values.getOrElse(index) { 0L })
        out.write(bytes.array())
    }

    fun flush() = out.flush()

    fun close() = out.close()
}

/**
 * For the latency measurement: what the instance recorded last queued for the
 * output stream, beside that instance's files, as `.ring` records of four
 * little-endian 64-bit words: the write's number, where its block starts in
 * the stream's count of hosted frames (or, when the engine did not take it, a
 * negative code: -1 the opening no longer plays, -2 another rate, -3 another
 * pusher and -4 no room, each after the write tried again until its bound),
 * and the clock before and after the write. The latency tap of the stream records
 * which of those frames each callback played. Null when nothing is recorded.
 */
internal fun debugHostedRingObserver(): ((Long, Int, Long) -> Unit)? {
    val (folder, stem) = latestHostedCapture ?: return null
    return HostedRingRecorder(File(folder, stem))::written
}

private class HostedRingRecorder(private val stem: File) {
    private var records: LongRecords? = null
    private var writes = 0L

    fun written(at: Long, @Suppress("UNUSED_PARAMETER") frames: Int, startedNs: Long) {
        val ended = System.nanoTime()
        val out = records ?: try {
            LongRecords(File("$stem.ring"), 4).also { records = it }
        } catch (error: Exception) {
            Log.w(HostedCaptureLogTag, "no ring recording", error)
            return
        }
        out.write(writes, at, startedNs, ended)
        writes += 1
        if (writes % 32L == 0L) out.flush()
    }
}

/**
 * What the instance recorded last queued for the output stream, after
 * MeloPresto Jammer's own gain (a mute, a lowered level), as its first
 * channel's 32-bit floats beside that instance's files (`.played.f32`).
 * The instance's own `.f32` is the plug-in's block before that gain.
 * The sink itself when nothing is recorded.
 */
internal fun debugHostedSink(sink: HostedAudioSink): HostedAudioSink {
    val (folder, stem) = latestHostedCapture ?: return sink
    return try {
        PlayedRecordingSink(sink, File(folder, "$stem.played.f32"))
    } catch (error: Exception) {
        Log.w(HostedCaptureLogTag, "no played recording", error)
        sink
    }
}

private class PlayedRecordingSink(private val inner: HostedAudioSink, file: File) : HostedAudioSink by inner {
    private val out = BufferedOutputStream(FileOutputStream(file), 1 shl 16)
    private var bytes = ByteBuffer.allocate(0)
    private var writes = 0L

    override fun write(left: FloatArray, right: FloatArray, frames: Int) {
        inner.write(left, right, frames)
        if (bytes.capacity() < frames * 4) bytes = ByteBuffer.allocate(frames * 4).order(ByteOrder.LITTLE_ENDIAN)
        bytes.clear()
        for (frame in 0 until frames) bytes.putFloat(left[frame])
        runCatching {
            out.write(bytes.array(), 0, frames * 4)
            writes += 1
            if (writes % 64L == 0L) out.flush()
        }
    }

    override fun close() {
        runCatching { out.close() }
        inner.close()
    }
}

/**
 * For the check of a plug-in that does not answer: the next block the
 * recorded instance renders waits [millis] milliseconds inside its call, as a
 * call into a plug-in app that does not return would.
 */
internal fun requestHostedHang(millis: Long) {
    pendingHostedHangMillis = millis.coerceIn(0L, 60_000L)
}

@Volatile private var pendingHostedHangMillis = 0L
