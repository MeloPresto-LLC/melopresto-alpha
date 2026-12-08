// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The engine's side, faked: it hands over whatever values a test queues, in the engine's packed layout. */
internal class HostedSynthEngineFake : HostedSynthEngine {
    @Volatile var opened: Pair<HostedSynthPlugin, String>? = null
    var openReply =
        """{"mode":"Mpe","route":"mpe","profile":"dexed-aap-0-9","reason":"MIDI 1 and MPE are confirmed","setup":[],"after_note_on_step":[2097153]}"""
    var refusal: String? = null
    val taken = java.util.concurrent.ConcurrentLinkedDeque<IntArray>()
    var afterRelease: IntArray = IntArray(0)
    var moreAfterRelease: IntArray? = null
    @Volatile var released = false
    @Volatile var closed = false
    val calls = java.util.concurrent.CopyOnWriteArrayList<String>()
    /** The serial of the current opening; like the real engine, the fake does nothing for a call that names another. */
    @Volatile var serial = 0L
    override fun openJson(serial: Long, plugin: HostedSynthPlugin, profilesJson: String): String {
        calls += "open"
        refusal?.let { throw IllegalStateException(it) }
        this.serial = serial
        opened = plugin to profilesJson
        closed = false
        released = false
        return openReply
    }
    /** The engine's packets for the opening, as the sink's channel takes them. */
    fun take(serial: Long, into: IntArray): Int {
        if (serial != this.serial || closed) return 0
        val next = taken.pollFirst() ?: return 0
        next.copyInto(into)
        return next.size
    }
    override fun release(serial: Long) {
        if (serial != this.serial || closed) return
        calls += "release"
        released = true
        taken += afterRelease
        moreAfterRelease?.let { taken += it }
    }
    override fun close(serial: Long): Long {
        if (serial != this.serial || closed) return 0
        calls += "close"
        closed = true
        return 0
    }
}

internal class HostedSynthInstanceFake(
    private val log: MutableList<String> = mutableListOf(),
    override val umpCapacityWords: Int = 2048,
) : HostedSynthInstance {
    val handed = java.util.concurrent.CopyOnWriteArrayList<List<Int>>()
    @Volatile var processed = 0
    @Volatile var alive = true
    @Volatile var closed = false
    @Volatile var closes = 0
    /** The name of the thread that closed the instance. */
    @Volatile var closedBy: String? = null
    var sample = 0.25f
    /** Thrown by the next [addUmp], once. */
    var addUmpFailure: Exception? = null
    /** Thrown by every [process] from now on. */
    @Volatile var processFailure: Throwable? = null
    /** The next [process] waits here, as a call into a plug-in app that does not answer; later calls do not wait. */
    @Volatile var stuckUntil: java.util.concurrent.CountDownLatch? = null
    override val presetNames = listOf("INIT", "BRASS 1")
    override fun addUmp(words: IntArray, offset: Int, count: Int) {
        addUmpFailure?.let { addUmpFailure = null; throw it }
        handed += words.slice(offset until offset + count)
    }
    override fun process(left: FloatArray, right: FloatArray): Boolean {
        processed += 1
        log += "process"
        stuckUntil?.let { stuckUntil = null; it.await() }
        processFailure?.let { throw it }
        if (alive) {
            left.fill(sample)
            right.fill(-sample)
        }
        // Once the connection has ended the host library leaves the last block it held where it
        // was, as measured in Part 1; the arrays are deliberately not touched here.
        return alive
    }
    override fun close() {
        log += "instance-close"
        closes += 1
        closedBy = Thread.currentThread().name
        closed = true
    }
}

/**
 * [paceMillis] makes a write take that long, as a real audio device does; then only the last block is kept.
 * The engine's packets are taken from [words], when a test queues some.
 */
internal class HostedAudioSinkFake(private val paceMillis: Long = 0, private val words: HostedSynthEngineFake? = null) : HostedAudioSink {
    /** Makes the next take wait this long, as a take waiting for a lock another thread holds would. */
    @Volatile var takeWaitMillis = 0L
    override fun take(serial: Long, into: IntArray): Int {
        val wait = takeWaitMillis
        if (wait > 0) {
            takeWaitMillis = 0
            Thread.sleep(wait)
        }
        return words?.take(serial, into) ?: 0
    }
    @Volatile var boundTo: Long? = null
    @Volatile var boundRate: Int? = null
    override fun bind(serial: Long, sampleRate: Int) { boundTo = serial; boundRate = sampleRate }
    /** What [awaitDemand] answers, as a test sets it. */
    @Volatile var demand = HostedDemand.Render
    override fun awaitDemand(timeoutNanos: Long): Int = demand.also { if (it != HostedDemand.Render) Thread.sleep(1) }
    val blocks = mutableListOf<Pair<List<Float>, List<Float>>>()
    @Volatile var last: Pair<List<Float>, List<Float>>? = null
    @Volatile var closed = false
    @Volatile var closedBy: String? = null
    override fun write(left: FloatArray, right: FloatArray, frames: Int) {
        val block = left.take(frames) to right.take(frames)
        last = block
        if (paceMillis > 0) Thread.sleep(paceMillis) else blocks += block
    }
    override fun close() {
        closedBy = Thread.currentThread().name
        closed = true
    }
    /** Every block's frames and each fade-out, in order, with the instance's own calls when a test shares the log. */
    var log: MutableList<String>? = null
    @Volatile var fadedOut = false
    override fun fadeOut() {
        fadedOut = true
        log?.add("fade-out")
    }
}

/** Waits, for at most two seconds, until [condition] holds; says whether it did. */
internal fun awaitUntil(condition: () -> Boolean): Boolean {
    val deadline = System.nanoTime() + 2_000_000_000L
    while (System.nanoTime() < deadline) {
        if (condition()) return true
        Thread.sleep(2)
    }
    return condition()
}

internal val DexedPlugin = HostedSynthPlugin(
    packageName = "org.androidaudioplugin.ports.juce.dexed",
    pluginId = "juceaap:44657864",
    displayName = "Dexed AAP",
    versionName = "1.0.0",
    versionCode = 130,
    hasMidi2Port = true,
)

class HostedSynthOutputTest {
    private val mark = HostedSynthPacketAfterNoteOn

    @Test
    fun theWordsHandedToThePlugInAreExactlyTheEnginesWordsInTheEnginesOrder() {
        // The words are deliberately not MIDI: if this class formed, changed or dropped a
        // message of its own, what the plug-in is handed would differ from what the engine wrote.
        val engine = HostedSynthEngineFake().apply {
            openReply = """{"mode":"Mpe","route":"mpe","profile":"p","reason":"r","after_note_on_step":[-559038737],
                "setup":[{"words":[-1414812757],"after_note_on":false},{"words":[305419896,-1],"after_note_on":false}]}"""
        }
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        val selection = output.connect(DexedPlugin, "[profiles]", instance, HostedAudioSinkFake(words = engine))
        assertEquals(HostedSynthSelection("Mpe", "mpe", "p", "r"), selection)
        assertEquals(DexedPlugin to "[profiles]", engine.opened, "the plug-in's facts and the profiles go to the engine unchanged")
        assertEquals(listOf(listOf(-1414812757, 305419896, -1)), instance.handed, "the setup the engine states is handed over first")

        // Two packets of one word and one of two words; the second is marked after_note_on.
        engine.taken += intArrayOf(1, 0x0BADF00D, 1 or mark, 0x1234ABCD, 2, 7, 8)
        assertTrue(output.renderBlock())
        assertEquals(
            listOf(0x0BADF00D, -559038737, 0x1234ABCD, 7, 8),
            instance.handed[1],
            "each packet in order; the marked one behind the step words the engine states, and nothing else",
        )
        assertTrue(output.renderBlock())
        assertEquals(2, instance.handed.size, "a block with no packet hands nothing over")
        assertEquals(2, instance.processed)
    }

    @Test
    fun eachBlockThePlugInRendersIsWrittenToTheAudioSink() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        assertTrue(output.renderBlock())
        assertEquals(List(4) { 0.25f } to List(4) { -0.25f }, sink.blocks.single())
    }

    @Test
    fun aPlugInWhoseConnectionEndedIsPlayedAsSilence() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        assertTrue(output.renderBlock())
        // The connection ends; the fake, like the host library, still holds its last block.
        instance.alive = false
        assertFalse(output.renderBlock(), "the caller is told the plug-in ended")
        assertEquals(List(4) { 0f } to List(4) { 0f }, sink.blocks.last(), "never the block the host library still holds")
    }

    @Test
    fun whileMutedTheSinkIsWrittenSilenceAndThePlugInStillRuns() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.muted = true
        assertTrue(output.renderBlock())
        assertEquals(List(4) { 0f } to List(4) { 0f }, sink.blocks.single())
        assertEquals(1, instance.processed)
    }

    @Test
    fun closingHandsOverTheReleasesBeforeTheInstanceCloses() {
        val log = mutableListOf<String>()
        val engine = HostedSynthEngineFake().apply { afterRelease = intArrayOf(1, 0x20814500) }
        val instance = HostedSynthInstanceFake(log)
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.close()
        assertEquals(listOf(0x20814500), instance.handed.last(), "the Note Off the engine states for what is still held")
        assertTrue(instance.processed >= 1, "and the plug-in renders a block that receives it")
        assertTrue(instance.closed)
        assertTrue(sink.closed)
        assertEquals(listOf("open", "release", "close"), engine.calls.toList())
        assertFalse(output.renderBlock(), "nothing plays after the close")
    }

    @Test
    fun closingAPlugInThatEndedHandsItNothing() {
        val engine = HostedSynthEngineFake().apply { afterRelease = intArrayOf(1, 0x20814500) }
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(words = engine))
        instance.alive = false
        assertFalse(output.renderBlock())
        val handedBefore = instance.handed.size
        output.close()
        assertEquals(handedBefore, instance.handed.size)
        assertTrue(instance.closed)
        assertTrue(engine.closed)
    }

    @Test
    fun wordsThatDoNotFitOneBlockAreCarriedToTheNextInTheirOrderAndNoneIsDropped() {
        val engine = HostedSynthEngineFake().apply {
            openReply = """{"mode":"Mpe","route":"mpe","profile":"p","reason":"r","after_note_on_step":[99],"setup":[]}"""
        }
        // An instance that takes four words at a time.
        val instance = HostedSynthInstanceFake(umpCapacityWords = 4)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(words = engine))
        // Packets A; B C; D marked (so 99 D); E: seven words, more than one block takes.
        engine.taken += intArrayOf(1, 0xA, 2, 0xB, 0xC, 1 or mark, 0xD, 1, 0xE)
        assertTrue(output.renderBlock())
        assertEquals(listOf(0xA, 0xB, 0xC), instance.handed.single(), "whole packets only: the marked packet and its step words do not fit")
        assertTrue(output.renderBlock())
        assertEquals(listOf(99, 0xD, 0xE), instance.handed[1], "what did not fit comes first in the next block, still in order")
        assertTrue(output.renderBlock())
        assertEquals(2, instance.handed.size)
    }

    @Test
    fun closingTakesEveryReleaseTheEngineStillHolds() {
        val engine = HostedSynthEngineFake().apply {
            afterRelease = intArrayOf(1, 0x20814500)
            moreAfterRelease = intArrayOf(1, 0x20824700)
        }
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(words = engine))
        output.close()
        assertEquals(listOf(listOf(0x20814500), listOf(0x20824700)), instance.handed, "the engine is asked until it has no more")
        assertTrue(instance.closed)
    }

    @Test
    fun aReplyThatCannotBeReadClosesTheInstanceTheSinkAndTheEnginesOutput() {
        // The engine opened its output, and then the reply lacks what this class needs.
        val engine = HostedSynthEngineFake().apply { openReply = """{"mode":"Mpe","route":"mpe"}""" }
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val error = runCatching { AapHostedSynthOutput(engine, 4).connect(DexedPlugin, "[]", instance, sink) }.exceptionOrNull()
        assertTrue(error != null)
        assertTrue(instance.closed, "the plug-in instance is not left running")
        assertTrue(sink.closed, "the audio sink is not left open")
        assertTrue(engine.closed, "the engine's output is closed, so the next synthesizer can be opened")
    }

    @Test
    fun aSetupThatDoesNotFitTheInstanceIsRefusedInPlainWordsAndNothingIsLeftOpen() {
        val engine = HostedSynthEngineFake().apply {
            openReply = """{"mode":"Mpe","route":"mpe","profile":"p","reason":"r","after_note_on_step":[],
                "setup":[{"words":[1,2],"after_note_on":false},{"words":[3],"after_note_on":false}]}"""
        }
        val instance = HostedSynthInstanceFake(umpCapacityWords = 2)
        val sink = HostedAudioSinkFake(words = engine)
        val error = runCatching { AapHostedSynthOutput(engine, 4).connect(DexedPlugin, "[]", instance, sink) }.exceptionOrNull()
        assertEquals("the synthesizer's setup is 3 UMP words and its instance takes 2 at a time", error?.message)
        assertTrue(instance.handed.isEmpty(), "no part of a setup is handed over")
        assertTrue(instance.closed && sink.closed && engine.closed)
    }

    @Test
    fun aFailureWhileTheSetupIsHandedOverLeavesNothingOpen() {
        val engine = HostedSynthEngineFake().apply {
            openReply = """{"mode":"Mpe","route":"mpe","profile":"p","reason":"r","after_note_on_step":[],"setup":[{"words":[1],"after_note_on":false}]}"""
        }
        // Not a RuntimeException: on Android a reply that cannot be read is a checked exception too.
        val instance = HostedSynthInstanceFake().apply { addUmpFailure = java.io.IOException("the plug-in app has gone") }
        val sink = HostedAudioSinkFake(words = engine)
        val error = runCatching { AapHostedSynthOutput(engine, 4).connect(DexedPlugin, "[]", instance, sink) }.exceptionOrNull()
        assertEquals("the plug-in app has gone", error?.message)
        assertTrue(instance.closed && sink.closed && engine.closed)
    }

    @Test
    fun aFailureInsideThePlugInsCallIsPlayedAsSilenceAndToldAsTheConnectionEnding() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        assertTrue(output.renderBlock())
        instance.processFailure = IllegalStateException("the host library failed")
        assertFalse(output.renderBlock(), "a failure is the connection ending, never an exception for the caller")
        assertEquals(List(4) { 0f } to List(4) { 0f }, sink.blocks.last())
    }

    @Test
    fun onceItsThreadHasStartedThatThreadAloneReleasesAndClosesThePlugIn() {
        val engine = HostedSynthEngineFake().apply { afterRelease = intArrayOf(1, 0x20814500) }
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(paceMillis = 1, words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        var endings = 0
        output.start(raisePriority = {}, ended = { endings += 1 })
        assertTrue(awaitUntil { instance.processed > 3 }, "the thread plays block after block")
        output.close()
        assertTrue(instance.closed && sink.closed && engine.closed, "the close waits for the teardown")
        assertEquals("melo-hosted-synth", instance.closedBy, "the thread that ran the plug-in is the one that closes it")
        assertEquals("melo-hosted-synth", sink.closedBy)
        assertEquals(listOf(0x20814500), instance.handed.last(), "after it handed over the release the engine states")
        assertEquals(listOf("open", "release", "close"), engine.calls.toList())
        assertEquals(1, instance.closes)
        assertEquals(0, endings, "a close is not the connection ending")
    }

    @Test
    fun aCloseWhileThePlugInDoesNotAnswerWaitsABoundedTimeAndLeavesThePlugInToItsThread() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(paceMillis = 1, words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.start(raisePriority = {}, ended = {})
        assertTrue(awaitUntil { instance.processed > 3 })
        val answer = java.util.concurrent.CountDownLatch(1)
        instance.stuckUntil = answer
        assertTrue(awaitUntil { instance.stuckUntil == null }, "the thread is inside the plug-in's call")
        val processedBefore = instance.processed
        val began = System.nanoTime()
        output.close()
        assertTrue(System.nanoTime() - began < 1_500_000_000L, "the close returns although the plug-in does not answer")
        assertFalse(instance.closed, "the caller's thread does not close an instance another thread is inside")
        assertFalse(sink.closed)
        assertEquals(processedBefore, instance.processed, "and makes no call into it")
        assertTrue(engine.closed, "the engine's output is closed, so the next synthesizer can be opened")
        answer.countDown()
        assertTrue(awaitUntil { instance.closed && sink.closed }, "the plug-in's thread finishes the teardown when the call returns")
        assertEquals("melo-hosted-synth", instance.closedBy)
        assertEquals(listOf("open", "release", "close"), engine.calls.toList(), "the engine is released and closed once")
    }

    @Test
    fun anErrorInsideThePlugInsCallEndsThePlayingAndNeverTheThreadUncaught() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(paceMillis = 1, words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        val endings = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
        assertTrue(awaitUntil { instance.processed > 3 })
        instance.processFailure = NoSuchMethodError("a method the host library expected is missing")
        assertTrue(awaitUntil { endings.get() == 1 }, "the caller is told once that the synthesizer ended")
        assertTrue(awaitUntil { instance.closed && sink.closed && engine.closed }, "and the thread closes everything")
        assertEquals(List(4) { 0f } to List(4) { 0f }, sink.last, "silence was the last thing played")
        output.close()
        assertEquals(1, instance.closes)
        assertEquals(1, endings.get())
    }

    @Test
    fun everyStartedOutputPlays() {
        // The thread must find itself started: an output whose thread ends before its first block is silent for good.
        repeat(300) {
            val instance = HostedSynthInstanceFake()
            val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 4)
            output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(paceMillis = 1))
            output.start(raisePriority = {}, ended = {})
            assertTrue(awaitUntil { instance.processed > 0 }, "start $it never played a block")
            output.close()
        }
    }

    @Test
    fun theSinkIsBoundToTheOpeningItPlaysFor() {
        val engine = HostedSynthEngineFake()
        val sink = HostedAudioSinkFake(words = engine)
        AapHostedSynthOutput(engine, blockFrames = 4).connect(DexedPlugin, "[]", HostedSynthInstanceFake(), sink)
        assertEquals(engine.serial, sink.boundTo, "the sink names this opening, so a late thread of an earlier one is refused")
        assertEquals(48_000, sink.boundRate, "and the rate the instance renders at")
    }

    @Test
    fun aPlugInThatStopsAnsweringWhilePlayingIsToldAsEndedOnce() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 4, stallNanos = 100_000_000L)
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(paceMillis = 1, words = engine))
        val endings = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
        assertTrue(awaitUntil { instance.processed > 3 })
        val answer = java.util.concurrent.CountDownLatch(1)
        instance.stuckUntil = answer
        assertTrue(awaitUntil { endings.get() == 1 }, "a call that does not return is told as the plug-in ending")
        output.close()
        assertTrue(engine.closed, "the engine's output is closed, so the next synthesizer can be opened")
        answer.countDown()
        assertTrue(awaitUntil { instance.closed })
        Thread.sleep(150)
        assertEquals(1, endings.get(), "and told once, though the call returns later")
    }

    @Test
    fun aPlugInThatKeepsAnsweringIsNeverToldAsEnded() {
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 4, stallNanos = 100_000_000L)
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(paceMillis = 1))
        val endings = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
        Thread.sleep(400)
        output.close()
        assertEquals(0, endings.get())
    }

    @Test
    fun aRefusedPlugInClosesItsInstanceAndItsSinkAndStatesTheReason() {
        val engine = HostedSynthEngineFake().apply { refusal = "this plug-in states no input port that takes UMP" }
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(words = engine)
        val error = runCatching { AapHostedSynthOutput(engine, 4).connect(DexedPlugin, "[]", instance, sink) }.exceptionOrNull()
        assertTrue(error?.message.orEmpty().contains("no input port that takes UMP"))
        assertTrue(instance.closed)
        assertTrue(sink.closed)
        assertTrue(instance.handed.isEmpty())
    }

    @Test
    fun aLockWaitOutsideThePlugInIsNeverToldAsThePlugInEnding() {
        // Another thread holds the engine's lock for 400 ms (a stream opening on a Bluetooth route,
        // a tuning rebuild): taking the words waits, the plug-in answers every call at once.
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 4, stallNanos = 250_000_000L)
        val sink = HostedAudioSinkFake(paceMillis = 1, words = engine).apply { takeWaitMillis = 400 }
        output.connect(DexedPlugin, "[]", instance, sink)
        val endings = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
        assertTrue(awaitUntil { instance.processed > 20 })
        output.close()
        assertEquals(0, endings.get(), "the watch times only the call into the plug-in")
    }

    @Test
    fun aWatchThatWasItselfHeldUpAsInAFrozenProcessDoesNotTellAnEnd() {
        // The whole process is frozen for 600 ms while the audio thread is inside a call: the watch
        // sleeps through it too. Thawed, the call returns at once; that is no plug-in that ended.
        val freeze = java.util.concurrent.atomic.AtomicBoolean(false)
        val frozen = java.util.concurrent.CountDownLatch(1)
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 4, stallNanos = 250_000_000L, watchSleep = { millis ->
            if (freeze.getAndSet(false)) {
                frozen.countDown()
                Thread.sleep(600)
            } else {
                Thread.sleep(millis)
            }
        })
        output.connect(DexedPlugin, "[]", instance, HostedAudioSinkFake(paceMillis = 1))
        val endings = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
        assertTrue(awaitUntil { instance.processed > 3 })
        freeze.set(true)
        frozen.await()
        val thaw = java.util.concurrent.CountDownLatch(1)
        instance.stuckUntil = thaw
        Thread.sleep(550)
        thaw.countDown()
        Thread.sleep(400)
        output.close()
        assertEquals(0, endings.get(), "the watch counts only time it was awake for")
    }

    @Test
    fun aStreamThatStopsCallingBackLeavesThePlugInUncalledUntilItResumes() {
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(paceMillis = 1)
        val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.start(raisePriority = {}, ended = {})
        assertTrue(awaitUntil { instance.processed > 3 })
        sink.demand = HostedDemand.Stalled
        Thread.sleep(20)
        val stalledAt = instance.processed
        Thread.sleep(100)
        assertEquals(stalledAt, instance.processed, "the plug-in renders nothing while the stream has stopped")
        sink.demand = HostedDemand.Render
        assertTrue(awaitUntil { instance.processed > stalledAt + 3 }, "and renders again when it resumes")
        output.close()
    }

    @Test
    fun aStreamNowAtAnotherRateAsksForTheSynthesizerToBeOpenedAgainNotForAFallBack() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake()
        val sink = HostedAudioSinkFake(paceMillis = 1, words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        val endings = java.util.concurrent.atomic.AtomicInteger()
        val restarts = java.util.concurrent.atomic.AtomicInteger()
        output.start(raisePriority = {}, ended = { endings.incrementAndGet() }, restart = { restarts.incrementAndGet() })
        assertTrue(awaitUntil { instance.processed > 3 })
        sink.demand = HostedDemand.RateChanged
        assertTrue(awaitUntil { restarts.get() == 1 && instance.closed && engine.closed })
        assertEquals(0, endings.get())
    }

    @Test
    fun theSoundIsFadedOutBeforeTheReleaseRoundsSoTheStreamNeverRunsDryMidWave() {
        // The release rounds are calls into the plug-in whose blocks are not played; the stream holds about
        // 6.7 ms, so the fade must start before them, not after them.
        val log = java.util.Collections.synchronizedList(mutableListOf<String>())
        val engine = HostedSynthEngineFake().apply { afterRelease = intArrayOf(1, 0x20814500) }
        val instance = HostedSynthInstanceFake(log)
        val sink = HostedAudioSinkFake(words = engine).apply { this.log = log }
        val output = AapHostedSynthOutput(engine, blockFrames = 4)
        output.connect(DexedPlugin, "[]", instance, sink)
        assertTrue(output.renderBlock())
        log.clear()
        output.close()
        assertEquals("fade-out", log.firstOrNull(), "the fade starts before the first release round: $log")
        assertTrue(log.count { it == "process" } >= 1, "and the Note Offs still reach the plug-in afterwards")
    }

    @Test
    fun muteAndUnmuteAreRampedOverOneBlockNeverCut() {
        val engine = HostedSynthEngineFake()
        val instance = HostedSynthInstanceFake().apply { sample = 0.8f }
        val sink = HostedAudioSinkFake(words = engine)
        val output = AapHostedSynthOutput(engine, blockFrames = 8)
        output.connect(DexedPlugin, "[]", instance, sink)
        assertTrue(output.renderBlock())
        output.muted = true
        assertTrue(output.renderBlock())
        assertTrue(output.renderBlock())
        output.muted = false
        assertTrue(output.renderBlock())
        val heard = sink.blocks.flatMap { it.first }
        val steps = heard.zipWithNext { a, b -> kotlin.math.abs(b - a) }
        assertTrue(steps.max() <= 0.8f / 8 + 1e-6f, "the largest step is ${steps.max()}: a cut")
        assertEquals(List(8) { 0f }, sink.blocks[2].first, "silent once muted")
        assertEquals(0.8f, sink.blocks[3].first.last(), "full again by the end of the block after the unmute")
    }

    @Test
    fun aPlugInIsOpenedOnlyAtARateTheStreamHasStated() {
        val rates = ArrayDeque(listOf(0, 0, 0, 44_100))
        val pauses = mutableListOf<Long>()
        assertEquals(44_100, awaitStreamRate({ rates.removeFirst() }, pause = { pauses += it }), "it waits for the stream's first start")
        assertEquals(3, pauses.size)
        assertEquals(null, awaitStreamRate({ 0 }, timeoutMillis = 30), "and never guesses a rate the stream did not state")
    }
}
