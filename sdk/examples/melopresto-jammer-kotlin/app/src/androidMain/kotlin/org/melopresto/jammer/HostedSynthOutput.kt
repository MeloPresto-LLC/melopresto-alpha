// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.locks.LockSupport
import org.json.JSONArray
import org.json.JSONObject

/**
 * One installed AAP plug-in. AAP is Audio Plugins For Android: each
 * synthesizer is its own installed app, which a host app calls across
 * processes. These are facts as Android and the AAP host library state them;
 * the shared selection in Rust decides from them, and nothing here does.
 */
internal enum class SynthAvailability { Ready, Sleeping, Disabled }

internal data class HostedSynthPlugin(
    val packageName: String,
    val pluginId: String,
    val displayName: String,
    val versionName: String,
    val versionCode: Long,
    /** Whether the plug-in states an input port that takes UMP (Universal MIDI Packets). */
    val hasMidi2Port: Boolean,
    val availability: SynthAvailability = SynthAvailability.Ready,
    /** The installed app's label, as the phone's Settings lists it. */
    val settingsAppName: String = displayName,
) {
    /** What a choice of this plug-in is stored by. */
    val identity: String = "aap:$packageName/$pluginId"

    // Both APKs verify the same bundled plug-in bytes against the Jammer measurements.
    // Android discovery, binding and stored choices always use the installed package.
    val measuredPackageName: String
        get() = if (identity in OutputChoiceStore.OwnSynthIdentities) "com.melopresto.jammer" else packageName
}

/**
 * The engine's side of the hosted synthesizer output: Rust selects the mode
 * and forms every word. The engine has one such output at a time. The app
 * gives each opening a serial number and names it in every later call; a
 * call that names an earlier opening does nothing, so a thread that still
 * finishes with one synthesizer can never touch the next one's output.
 */
internal interface HostedSynthEngine {
    /**
     * Opens the output for a plug-in as the opening [serial]; from here on
     * the output stream plays its frames. The reply states the mode, the
     * route, the matching profile, the reason, the setup packets and the
     * words that place a packet marked `after_note_on`. Throws when the
     * plug-in cannot be served.
     */
    fun openJson(serial: Long, plugin: HostedSynthPlugin, profilesJson: String): String

    /** Ends the plug-in's part in the performance; the releases of what it holds are then taken with [HostedAudioSink.take]. */
    fun release(serial: Long)

    /** Closes the output; returns how many notes were left out for want of a free channel. */
    fun close(serial: Long): Long
}

/** The mark of a packet that must follow the Note On of the same note; see [HostedAudioSink.take]. */
internal const val HostedSynthPacketAfterNoteOn = 1 shl 8

/**
 * What the shared selection chose for a hosted synthesizer. [route] is the
 * engine's one word for how a note's pitch is carried: `mpe` (each note on
 * its own channel with its own pitch), `key_number_only`, or `other`.
 */
internal data class HostedSynthSelection(val mode: String, val route: String, val profile: String?, val reason: String)

/** One running instance of a hosted synthesizer, as the host library's wrapper gives it. */
internal interface HostedSynthInstance : AutoCloseable {
    /** The most UMP words one call of [addUmp] takes. */
    val umpCapacityWords: Int

    /** The names of the plug-in's own presets, in its order. */
    val presetNames: List<String>

    /** Hands the plug-in UMP words for its next block, in order. */
    fun addUmp(words: IntArray, offset: Int, count: Int)

    /** Renders one block. Returns false, having written silence, once the plug-in app's connection has ended. */
    fun process(left: FloatArray, right: FloatArray): Boolean

    /** The rate the instance was opened at, in frames per second. */
    val sampleRate: Int get() = HostedDefaultSampleRate
}

/** The rate a hosted synthesizer is opened at when the output stream has not stated its own. */
internal const val HostedDefaultSampleRate = 48_000

/** What a [HostedAudioSink] tells the thread that renders. */
internal object HostedDemand {
    /** Render the next block now. */
    const val Render = 0
    /** Nothing is wanted yet; ask again. */
    const val Wait = 1
    /** The output stream has stopped calling back: render nothing, ask again. */
    const val Stalled = 2
    /** This opening no longer plays. */
    const val Gone = 3
    /** The output stream runs at another rate than the plug-in: open the plug-in again at the stream's rate. */
    const val RateChanged = 4
}

/** Where the plug-in's audio is played. */
internal interface HostedAudioSink : AutoCloseable {
    /** Names the opening of the engine's output that every later write is for, and the rate its blocks are rendered at. */
    fun bind(serial: Long, sampleRate: Int) {}

    /**
     * Waits, at most [timeoutNanos], until the next block is wanted, and
     * says what to do: one of [HostedDemand]. A sink with no stream behind
     * it wants every block at once.
     */
    fun awaitDemand(timeoutNanos: Long): Int = HostedDemand.Render

    /**
     * Writes the packets for the notes played since the last call into
     * [into] and returns how many values it wrote; 0 for an opening other
     * than [serial]. Each packet is one heading value and then its UMP words:
     * the heading's low eight bits count the words, and
     * [HostedSynthPacketAfterNoteOn] marks a packet that must follow the Note
     * On of the same note.
     */
    fun take(serial: Long, into: IntArray): Int

    /** Queues one rendered block. */
    fun write(left: FloatArray, right: FloatArray, frames: Int)

    /**
     * The sound of the bound opening ends now: the stream fades out what it
     * still holds of it, and nothing written later is played.
     */
    fun fadeOut() {}
}

/**
 * The output stream's side of the hosted synthesizer's audio: MeloPresto
 * Jammer's one output stream, in the Rust engine, plays the frames queued
 * through a [HostedAudioChannel], and silence when there are none; it never
 * waits for them.
 */
internal interface HostedAudioEngine {
    /** The rate the output stream runs at, in frames per second; 0 before it first started. */
    fun streamRate(): Int

    /** Opens the hosted thread's own way to the stream; null once the engine is gone. */
    fun openChannel(): HostedAudioChannel?
}

/**
 * The hosted thread's own way to the output stream. Its calls take no lock
 * that another thread holds for long, and make no object. One thread uses
 * it, and closes it once.
 */
internal interface HostedAudioChannel : AutoCloseable {
    /** The packets for the notes played since the last call; see [HostedAudioSink.take]. */
    fun take(serial: Long, into: IntArray): Int

    /**
     * Queues one block rendered at [rate] for the opening [serial]. Returns
     * where it starts in the stream's count of hosted frames, or why not:
     * [PlayGone], [PlayRate], [PlayBusy] or [PlayFull]. Never waits.
     */
    fun play(serial: Long, rate: Int, left: FloatArray, right: FloatArray, frames: Int): Long

    /**
     * Waits, at most [timeoutNanos], until the stream wants a block: while
     * fewer frames are queued than one callback takes plus [reserveFrames],
     * or one [blockFrames] more when a note waits. Returns the demand in
     * bits 56 to 59 (a [HostedDemand]), a waiting note in bit 55, the frames
     * the last callback took in bits 24 to 39 and the frames queued in bits 0 to 23.
     */
    fun await(serial: Long, rate: Int, reserveFrames: Int, blockFrames: Int, timeoutNanos: Long): Long

    /** The opening [serial]'s sound ends now: the stream fades out what it holds of it, and refuses its later pushes. */
    fun fadeOut(serial: Long)

    companion object {
        const val PlayGone = -1L
        const val PlayRate = -2L
        const val PlayBusy = -3L
        const val PlayFull = -4L
    }
}

/**
 * Plays the hosted synthesizer through the engine's output stream.
 *
 * Pacing. The thread renders while fewer frames are queued than one
 * callback takes plus [reserveFrames]: the reserve absorbs a late render, and
 * after a shortfall blocks are rendered one after another until it is back.
 * Each queued frame is delay: a note is rendered into the next block, which
 * plays after every frame already queued, so the reserve adds its own length
 * to every note. A waiting note may bring one block forward, never more. The
 * stream's callback wakes the thread; it does not poll. When the stream
 * stops calling back, nothing is rendered and what was queued is dropped.
 *
 * A rendered block is never thrown away while its synthesizer plays: a push
 * the stream cannot take at once is tried again until it is taken, until the
 * opening no longer plays, or until the stream has stopped for longer than
 * [STALL_NANOS] (its queue is then dropped anyway). [observer] is a debug
 * build's recorder.
 */
internal class EngineAudioSink(
    private val engine: HostedAudioEngine,
    private val blockFrames: Int,
    private val reserveFrames: Int = HostedReserveFrames,
    private val observer: ((Long, Int, Long) -> Unit)? = null,
) : HostedAudioSink {
    private var channel: HostedAudioChannel? = null
    private var serial = -1L
    private var rate = 0

    override fun bind(serial: Long, sampleRate: Int) {
        if (channel == null) channel = engine.openChannel()
        this.serial = serial
        this.rate = sampleRate
    }

    override fun awaitDemand(timeoutNanos: Long): Int {
        val channel = channel ?: return HostedDemand.Gone
        val state = channel.await(serial, rate, reserveFrames, blockFrames, timeoutNanos)
        return ((state ushr 56) and 0xF).toInt()
    }

    override fun take(serial: Long, into: IntArray): Int = channel?.take(serial, into) ?: 0

    override fun fadeOut() {
        channel?.fadeOut(serial)
    }

    override fun write(left: FloatArray, right: FloatArray, frames: Int) {
        val channel = channel ?: return
        val started = System.nanoTime()
        var at: Long
        while (true) {
            at = channel.play(serial, rate, left, right, frames)
            if (at >= 0 || at == HostedAudioChannel.PlayGone || at == HostedAudioChannel.PlayRate) break
            if (System.nanoTime() - started > STALL_NANOS) break
            LockSupport.parkNanos(RetryNanos)
        }
        observer?.invoke(at, frames, started)
    }

    override fun close() {
        channel?.let { runCatching { it.close() } }
        channel = null
        serial = -1
    }

    companion object {
        /** How long a push is tried again: as long as the engine takes to call a stream that stops calling back stopped. */
        const val STALL_NANOS = 50_000_000L
        /** Between tries of a push the stream could not take at once. */
        const val RetryNanos = 100_000L
    }
}

/** The output stream has not started, so no plug-in can be opened at its rate yet: not a failure of the synthesizer. */
internal class HostedStreamNotReady : IllegalStateException("the sound output has not started, so its rate is not known")

/**
 * The output stream's rate, once it is known: a plug-in is opened only at
 * the rate the stream runs at. Asks [streamRate] until it states one (the
 * stream has started), for at most [timeoutMillis]; null if it never does.
 */
internal fun awaitStreamRate(streamRate: () -> Int, timeoutMillis: Long = 2_000L, pause: (Long) -> Unit = Thread::sleep): Int? {
    val deadline = System.nanoTime() + timeoutMillis * 1_000_000L
    while (true) {
        val rate = streamRate()
        if (rate > 0) return rate
        if (System.nanoTime() >= deadline) return null
        pause(10L)
    }
}

/**
 * The reserve the hosted thread keeps queued beyond one callback: one
 * block, 2.7 ms at 48 kHz. Each frame of it adds as much delay to every
 * note; see `sdk/conformance/realtime-export/android-aap/results/README.md`
 * for the measurement it was chosen from.
 */
internal const val HostedReserveFrames = 128

/**
 * Plays the notes the jammist plays on one hosted AAP synthesizer. It
 * carries only: the session crate selects the mode, the shared projector
 * forms every word, and the engine states each note's pitch. This class
 * hands the plug-in exactly the words the engine wrote, in the engine's
 * order, runs the plug-in's audio and plays what it renders. No word is
 * dropped: packets that do not fit one block wait, whole and in order, for
 * the next.
 *
 * A packet marked `after_note_on` is placed behind the step words the engine
 * states for it, so that it reaches the plug-in after its Note On.
 *
 * One thread owns the plug-in instance. Until [start] that is the caller's
 * thread. From [start] on it is the audio thread alone: it asks the sink
 * whether a block is wanted, hands over words, renders, and, when told to
 * stop or when the plug-in ends, does the whole teardown itself. Nothing
 * that goes wrong on that thread is thrown out of it: every failure is
 * played as silence and told as the plug-in ending.
 *
 * A watch thread tells the plug-in's end when one call into the plug-in app
 * has not returned after [stallNanos]. It times the call alone: waits for a
 * lock, for the stream or for words are not the plug-in's. A watch that was
 * itself held up (a frozen and thawed process) starts its count again.
 */
internal class AapHostedSynthOutput(
    private val engine: HostedSynthEngine,
    private val blockFrames: Int,
    /** A call into the plug-in app that takes longer than this, one that does not answer, is told as the plug-in ending. */
    private val stallNanos: Long = DefaultStallNanos,
    /** How the watch sleeps between looks; a test holds it up as a frozen process would. */
    private val watchSleep: (Long) -> Unit = Thread::sleep,
) : AutoCloseable {
    private var instance: HostedSynthInstance? = null
    private var sink: HostedAudioSink? = null
    private var serial = 0L
    private var stepWords = IntArray(0)
    private val packed = IntArray(PackedValues)
    /** Packets taken from the engine and not yet handed over, in the engine's packed layout and order. */
    private var waiting = IntArray(PackedValues)
    private var waitingValues = 0
    private var block = IntArray(0)
    private val left = FloatArray(blockFrames)
    private val right = FloatArray(blockFrames)
    private var alive = false
    @Volatile private var audio: Thread? = null
    @Volatile private var stopRequested = false
    private val finished = CountDownLatch(1)
    /** Set by whichever thread releases and closes the engine's output; it is done once. */
    private val engineFinished = AtomicBoolean(false)
    private val tornDown = AtomicBoolean(false)
    /** Set when the caller has been told that the plug-in ended; it is told once. */
    private val endedTold = AtomicBoolean(false)
    /** When the call into the plug-in in progress began; 0 while none is. */
    @Volatile private var callStartedNanos = 0L
    /** Counts the calls into the plug-in, so that the watch knows one call from the next. */
    @Volatile private var calls = 0L

    /** While true the plug-in still runs and is handed every word, and silence is played. */
    @Volatile var muted = false
    /** The gain the last block ended at: a mute or an unmute is ramped over one block. None before the first block. */
    private var muteGain = Float.NaN

    /**
     * Opens the engine's output for [plugin] and hands the instance what
     * prepares it. Whatever fails, nothing is left open: on a refusal the
     * instance and the sink are closed, on any failure after the engine
     * opened its output that output is closed too, and the cause is thrown.
     */
    fun connect(
        plugin: HostedSynthPlugin,
        profilesJson: String,
        instance: HostedSynthInstance,
        sink: HostedAudioSink,
    ): HostedSynthSelection {
        check(this.instance == null && !tornDown.get()) { "This output already plays or played a synthesizer" }
        val opening = NextSerial.incrementAndGet()
        val reply = try {
            engine.openJson(opening, plugin, profilesJson)
        } catch (refusal: Throwable) {
            runCatching { instance.close() }
            runCatching { sink.close() }
            throw refusal
        }
        try {
            val description = JSONObject(reply)
            val steps = description.getJSONArray("after_note_on_step").ints()
            val setup = description.getJSONArray("setup")
            val packets = (0 until setup.length()).map { index ->
                val packet = setup.getJSONObject(index)
                packet.getJSONArray("words").ints() to packet.getBoolean("after_note_on")
            }
            val selection = HostedSynthSelection(
                mode = description.getString("mode"),
                route = description.getString("route"),
                profile = description.optString("profile").takeIf { !description.isNull("profile") },
                reason = description.getString("reason"),
            )
            val capacity = instance.umpCapacityWords
            val needed = packets.sumOf { (words, marked) -> words.size + if (marked) steps.size else 0 }
            check(needed <= capacity) { "the synthesizer's setup is $needed UMP words and its instance takes $capacity at a time" }
            val words = IntArray(capacity)
            var count = 0
            for ((packet, marked) in packets) {
                if (marked) {
                    steps.copyInto(words, count)
                    count += steps.size
                }
                packet.copyInto(words, count)
                count += packet.size
            }
            if (count > 0) instance.addUmp(words, 0, count)
            sink.bind(opening, instance.sampleRate)
            serial = opening
            stepWords = steps
            block = words
            this.instance = instance
            this.sink = sink
            alive = true
            return selection
        } catch (failure: Throwable) {
            runCatching { engine.close(opening) }
            runCatching { instance.close() }
            runCatching { sink.close() }
            throw failure
        }
    }

    /**
     * One audio block: the packets for the notes played since the last block
     * are handed over, the plug-in renders, and the block is played. Returns
     * false once the plug-in app's connection has ended, or once anything in
     * the block failed; silence was played. Called by the thread that owns
     * the instance.
     */
    fun renderBlock(): Boolean {
        val instance = instance ?: return false
        val sink = sink ?: return false
        if (alive) {
            alive = try {
                handOver(instance, if (engineFinished.get()) 0 else takeWords(sink))
                inPlugIn { instance.process(left, right) }
            } catch (failure: Throwable) {
                false
            }
        }
        if (!alive) {
            // An ended plug-in's last block is still where the host library left it: it is never played.
            left.fill(0f)
            right.fill(0f)
        } else {
            // A mute or an unmute goes from the last block's gain to the new one across this block.
            val target = if (muted) 0f else 1f
            if (muteGain.isNaN()) muteGain = target
            if (muteGain == 0f && target == 0f) {
                left.fill(0f)
                right.fill(0f)
            } else if (muteGain != target) {
                for (frame in 0 until blockFrames) {
                    val gain = muteGain + (target - muteGain) * (frame + 1) / blockFrames
                    left[frame] *= gain
                    right[frame] *= gain
                }
                muteGain = target
            }
        }
        try {
            sink.write(left, right, blockFrames)
        } catch (failure: Throwable) {
            alive = false
        }
        return alive
    }

    /** Runs one call into the plug-in, stamped for the watch. */
    private inline fun <T> inPlugIn(call: () -> T): T {
        calls += 1
        callStartedNanos = System.nanoTime() or 1L
        try {
            return call()
        } finally {
            callStartedNanos = 0L
        }
    }

    /** The packets for the notes played since the last block. */
    private fun takeWords(sink: HostedAudioSink): Int = sink.take(serial, packed)

    /**
     * Starts the audio thread, which from here on owns the instance: it
     * plays block after block, as the sink wants them, until [close], and
     * then releases and closes everything itself. [ended] is called once, on
     * that thread, if the plug-in ends by itself (its app's connection ended,
     * a call failed, or a call does not return). [restart] is called instead
     * when the output stream now runs at another rate than the plug-in, so
     * that the caller opens the plug-in again at the stream's rate.
     */
    fun start(raisePriority: () -> Unit, ended: () -> Unit, restart: () -> Unit = ended) {
        if (audio != null || instance == null) return
        val thread = Thread({ play(raisePriority, ended, restart) }, "melo-hosted-synth")
        thread.isDaemon = true
        // The field is set before the thread runs, so the thread can never find itself not yet started.
        audio = thread
        thread.start()
        Thread({ watch(ended) }, "melo-hosted-synth-watch").apply { isDaemon = true; start() }
    }

    /**
     * Tells the plug-in's end when one call into it has not returned after
     * [stallNanos]: the plug-in app does not answer, and the audio thread is
     * inside the call. The stream meanwhile plays silence and never waits for
     * it; the caller closes this output and tells the jammist. Only looks that came on time count: when the watch itself was
     * held up for more than two periods, the whole process was, and the count
     * starts again from that look.
     */
    private fun watch(ended: () -> Unit) {
        val periodMillis = maxOf(1L, stallNanos / 4 / 1_000_000L)
        var lookedAt = System.nanoTime()
        var watchedCall = -1L
        var since = 0L
        while (!stopRequested && finished.count > 0) {
            try {
                watchSleep(periodMillis)
            } catch (interrupted: InterruptedException) {
                return
            }
            val now = System.nanoTime()
            val late = now - lookedAt > 2 * periodMillis * 1_000_000L
            lookedAt = now
            val started = callStartedNanos
            val call = calls
            if (started == 0L) {
                watchedCall = -1L
                continue
            }
            if (late) {
                since = now
                watchedCall = call
            } else if (call != watchedCall) {
                since = started
                watchedCall = call
            }
            if (!stopRequested && finished.count > 0 && now - since > stallNanos) {
                if (endedTold.compareAndSet(false, true)) runCatching(ended)
                return
            }
        }
    }

    private fun play(raisePriority: () -> Unit, ended: () -> Unit, restart: () -> Unit) {
        try {
            var rateChanged = false
            val endedByItself = try {
                raisePriority()
                val sink = checkNotNull(sink)
                var playing = true
                while (playing && !stopRequested) {
                    when (sink.awaitDemand(AwaitNanos)) {
                        HostedDemand.Render -> playing = renderBlock()
                        HostedDemand.Gone -> playing = false
                        HostedDemand.RateChanged -> {
                            rateChanged = true
                            playing = false
                        }
                        // Wait, or a stream that stopped calling back: nothing is rendered.
                        else -> {}
                    }
                }
                !playing
            } catch (failure: Throwable) {
                alive = false
                true
            }
            if (endedByItself && !stopRequested && endedTold.compareAndSet(false, true)) runCatching(if (rateChanged) restart else ended)
            tearDown()
        } finally {
            finished.countDown()
        }
    }

    /**
     * Stops the output. Before [start] the caller's thread owns the instance
     * and does the teardown here. After [start] this only tells the audio
     * thread to stop and waits a bounded time for its teardown. If the wait
     * runs out, because the plug-in does not answer a call, this thread
     * touches neither the instance nor the sink: the audio thread closes
     * them when the call returns. Only the engine's output is closed from
     * here then, so that the next synthesizer can be opened; the
     * opening's serial keeps the late thread from the engine's next opening.
     */
    override fun close() {
        val thread = audio
        if (thread == null) {
            tearDown()
            return
        }
        stopRequested = true
        if (thread === Thread.currentThread()) return
        val done = try {
            finished.await(StopMillis, TimeUnit.MILLISECONDS)
        } catch (interrupted: InterruptedException) {
            Thread.currentThread().interrupt()
            false
        }
        if (!done && engineFinished.compareAndSet(false, true)) {
            runCatching { engine.release(serial) }
            runCatching { engine.close(serial) }
        }
    }

    /**
     * Releases every held note at the plug-in, lets it render that, and
     * closes the instance, the sink and the engine's output. Run once, by
     * the thread that owns the instance.
     */
    private fun tearDown() {
        if (!tornDown.compareAndSet(false, true)) return
        val instance = instance
        val sink = sink
        if (instance != null && engineFinished.compareAndSet(false, true)) {
            try {
                engine.release(serial)
                // The sound ends here, before the release rounds: the stream fades out what it still holds
                // (5.3 ms) while it holds it, instead of running dry under rounds that are not played. The
                // rounds are not played because a bounded release would itself need a fade at its bound;
                // they still hand the plug-in its Note Offs.
                sink?.fadeOut()
                // The engine is asked until it has no more, and each batch is rendered before the next is handed over.
                var rounds = 0
                while (alive && rounds < ReleaseRounds) {
                    val taken = if (sink != null) takeWords(sink) else 0
                    if (taken == 0 && waitingValues == 0) break
                    handOver(instance, taken)
                    alive = inPlugIn { instance.process(left, right) }
                    rounds += 1
                }
                repeat(ReleaseBlocks) { if (alive) alive = inPlugIn { instance.process(left, right) } }
            } catch (failure: Throwable) {
                alive = false
            } finally {
                runCatching { engine.close(serial) }
            }
        }
        alive = false
        runCatching { instance?.close() }
        runCatching { sink?.close() }
        this.instance = null
        this.sink = null
    }

    /**
     * Hands over, in order, as many whole waiting packets as one block
     * takes. [taken] values were just taken from the engine into [packed];
     * they join the packets still waiting from earlier blocks, behind them.
     */
    private fun handOver(instance: HostedSynthInstance, taken: Int) {
        if (taken > 0) {
            if (waitingValues + taken > waiting.size) waiting = waiting.copyOf(maxOf(waiting.size * 2, waitingValues + taken))
            packed.copyInto(waiting, waitingValues, 0, taken)
            waitingValues += taken
        }
        if (waitingValues == 0) return
        var read = 0
        var count = 0
        while (read < waitingValues) {
            val heading = waiting[read]
            val length = heading and 0xFF
            check(read + 1 + length <= waitingValues) { "the engine's packets end inside a packet" }
            val steps = if (heading and HostedSynthPacketAfterNoteOn != 0) stepWords.size else 0
            check(steps + length <= block.size) { "a packet of ${steps + length} UMP words does not fit an instance that takes ${block.size}" }
            if (count + steps + length > block.size) break
            stepWords.copyInto(block, count, 0, steps)
            count += steps
            waiting.copyInto(block, count, read + 1, read + 1 + length)
            count += length
            read += 1 + length
        }
        waiting.copyInto(waiting, 0, read, waitingValues)
        waitingValues -= read
        if (count > 0) inPlugIn { instance.addUmp(block, 0, count) }
    }

    private companion object {
        /** Room for the engine's packets of one block; the engine hands over no more at a time. */
        const val PackedValues = 512
        /** Blocks rendered after the last releases are handed over, so that the plug-in receives them. */
        const val ReleaseBlocks = 2
        /** The most batches of releases taken at a close. */
        const val ReleaseRounds = 64
        /** A call that takes longer is a plug-in that does not answer: many blocks of silence, never a short gap. */
        const val DefaultStallNanos = 250_000_000L
        /** The longest one ask of the sink waits, so that a close is seen soon. */
        const val AwaitNanos = 20_000_000L
        /** How long a close waits for the audio thread's teardown. */
        const val StopMillis = 500L
        /** Numbers the openings of the engine's output, across every output of the app. */
        val NextSerial = AtomicLong()
    }
}

private fun JSONArray.ints(): IntArray = IntArray(length()) { getLong(it).toInt() }
