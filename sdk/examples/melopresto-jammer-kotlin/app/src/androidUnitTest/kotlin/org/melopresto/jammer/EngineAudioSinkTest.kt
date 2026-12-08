// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * The output stream's side, faked as the engine's ring behaves: a queue of
 * [capacity] frames for the current opening at the stream's rate, which a
 * stream drains in callbacks of [callbackFrames]; a claim another pusher may
 * hold ([busyTries]); the pacing rule of `hosted_audio::demand`, a waiting
 * note included; and the flush of an opening or a closing, whose frames are
 * dropped but keep their room until the stream's next callback.
 */
internal class HostedAudioChannelFake(
    private val capacity: Int = 4096,
    private val callbackFrames: Int = 192,
) : HostedAudioChannel {
    private val lock = ReentrantLock()
    private val called = lock.newCondition()
    /** Every frame queued, left channel, in order; the stream takes from the front. */
    val queue = ArrayDeque<Float>()
    /** Every frame the stream played, left channel, in order; a lacking frame plays as NaN. */
    val played = mutableListOf<Float>()
    /** Frames a flush dropped that keep their room until the stream's next callback. */
    var heldBack = 0
    /** The words of the notes the stream took and the hosted thread has not, one array per note. */
    val notes = ArrayDeque<IntArray>()
    /** The current opening: the first serial the fake is called with, unless a test names one. */
    var opening = 0L
        set(value) {
            field = value
            adopted = true
        }
    private var adopted = false

    private fun current(serial: Long): Boolean {
        if (!adopted) opening = serial
        return serial == opening
    }
    var streamRate = 48_000
    @Volatile var busyTries = 0
    @Volatile var stalled = false
    @Volatile var closed = false
    var pushes = 0
    var fadedOut = 0
    val awaited = mutableListOf<List<Long>>()

    override fun take(serial: Long, into: IntArray): Int = lock.withLock {
        if (!current(serial)) return 0
        var count = 0
        while (notes.isNotEmpty() && count + notes.first().size <= into.size) {
            val words = notes.removeFirst()
            words.copyInto(into, count)
            count += words.size
        }
        count
    }

    override fun play(serial: Long, rate: Int, left: FloatArray, right: FloatArray, frames: Int): Long = lock.withLock {
        when {
            !sounding(serial) -> HostedAudioChannel.PlayGone
            rate != streamRate -> HostedAudioChannel.PlayRate
            busyTries > 0 -> HostedAudioChannel.PlayBusy.also { busyTries -= 1 }
            heldBack + queue.size + frames > capacity -> HostedAudioChannel.PlayFull
            else -> {
                val at = (played.size + queue.size).toLong()
                for (frame in 0 until frames) queue.addLast(left[frame])
                pushes += 1
                at
            }
        }
    }

    override fun await(serial: Long, rate: Int, reserveFrames: Int, blockFrames: Int, timeoutNanos: Long): Long {
        lock.lock()
        try {
            awaited += listOf(serial, rate.toLong(), reserveFrames.toLong(), blockFrames.toLong())
            var left = timeoutNanos
            while (true) {
                val target = callbackFrames + reserveFrames
                val note = notes.isNotEmpty()
                val room = capacity - heldBack - queue.size >= blockFrames
                val kind = when {
                    !sounding(serial) -> HostedDemand.Gone
                    rate != streamRate -> HostedDemand.RateChanged
                    stalled -> HostedDemand.Stalled
                    room && (queue.size < target || note && queue.size < target + blockFrames) -> HostedDemand.Render
                    else -> HostedDemand.Wait
                }
                if (kind != HostedDemand.Wait && kind != HostedDemand.Stalled || left <= 0) {
                    val noteBit = if (kind == HostedDemand.Render && note) 1L shl 55 else 0L
                    return (kind.toLong() shl 56) or noteBit or (callbackFrames.toLong() shl 24) or queue.size.toLong()
                }
                left = called.awaitNanos(left)
            }
        } finally {
            lock.unlock()
        }
    }

    /** The opening whose sound ended at the stream: its pushes are refused, its words are still taken, as the engine's `end_sound` does. */
    private var soundEnded = 0L

    override fun fadeOut(serial: Long) = lock.withLock {
        if (current(serial) && soundEnded != serial) {
            fadedOut += 1
            soundEnded = serial
            heldBack += queue.size
            queue.clear()
            called.signalAll()
        }
    }

    /** Whether the stream still plays the opening [serial]. */
    private fun sounding(serial: Long) = current(serial) && serial != soundEnded

    /** The next opening, as the engine's open makes it: what is queued is dropped and keeps its room until the next callback. */
    fun open(serial: Long) = lock.withLock { flushTo(serial) }

    /** The opening ends, as the engine's close makes it. */
    fun closeOpening() = lock.withLock { flushTo(0) }

    private fun flushTo(serial: Long) {
        opening = serial
        heldBack += queue.size
        queue.clear()
        notes.clear()
        called.signalAll()
    }

    /** A note the stream took, waiting for the hosted thread with its words. */
    fun note(vararg words: Int) = lock.withLock {
        notes.addLast(words)
        called.signalAll()
    }

    /** One callback of the stream: it acts on a flush, then takes what is queued, up to its size. */
    fun callback() = lock.withLock {
        heldBack = 0
        repeat(callbackFrames) { played += queue.removeFirstOrNull() ?: Float.NaN }
        called.signalAll()
    }

    /** Room for a test's frames: the stream takes [frames] now. */
    fun drain(frames: Int) = lock.withLock {
        repeat(frames) { queue.removeFirstOrNull()?.let { played += it } }
        called.signalAll()
    }

    override fun close() {
        closed = true
    }
}

internal class HostedAudioEngineFake(val channel: HostedAudioChannelFake = HostedAudioChannelFake()) : HostedAudioEngine {
    var opened = 0
    override fun streamRate(): Int = channel.streamRate
    override fun openChannel(): HostedAudioChannel = channel.also { opened += 1 }
}

class EngineAudioSinkTest {
    private fun bound(channel: HostedAudioChannelFake = HostedAudioChannelFake()): Pair<EngineAudioSink, HostedAudioChannelFake> {
        val sink = EngineAudioSink(HostedAudioEngineFake(channel), blockFrames = 128, reserveFrames = 128)
        sink.bind(1, 48_000)
        return sink to channel
    }

    @Test
    fun aBlockTheEngineCannotTakeAtOnceIsKeptAndQueuedNotDiscarded() {
        val (sink, channel) = bound()
        channel.busyTries = 3
        sink.write(FloatArray(128) { 0.75f }, FloatArray(128), 128)
        assertEquals(List(128) { 0.75f }, channel.queue.toList(), "the rendered block reaches the stream once the other pusher is done")
        assertEquals(1, channel.pushes)
    }

    @Test
    fun aBlockThatDoesNotFitWaitsForTheStreamToTakeFramesAndKeepsItsPlace() {
        val (sink, channel) = bound(HostedAudioChannelFake(capacity = 256))
        sink.write(FloatArray(128) { 1f }, FloatArray(128), 128)
        sink.write(FloatArray(128) { 2f }, FloatArray(128), 128)
        val stream = Thread { Thread.sleep(5); channel.drain(128) }.apply { start() }
        sink.write(FloatArray(128) { 3f }, FloatArray(128), 128)
        stream.join()
        assertEquals(List(128) { 1f }, channel.played, "the stream took the first block")
        assertEquals(List(128) { 2f } + List(128) { 3f }, channel.queue.toList(), "and the third waited, whole and in order, behind the second")
    }

    @Test
    fun aBlockForAnOpeningThatNoLongerPlaysOrAnotherRateIsNotQueued() {
        val (sink, channel) = bound()
        channel.opening = 2
        sink.write(FloatArray(128) { 1f }, FloatArray(128), 128)
        assertEquals(HostedDemand.Gone, sink.awaitDemand(0))
        channel.opening = 1
        channel.streamRate = 44_100
        sink.write(FloatArray(128) { 1f }, FloatArray(128), 128)
        assertEquals(HostedDemand.RateChanged, sink.awaitDemand(0), "the thread is told to open the plug-in again")
        assertTrue(channel.queue.isEmpty(), "nothing is played at the wrong rate or for another opening")
    }

    @Test
    fun aStreamThatStopsTakingFramesReleasesTheThreadAfterTheStallBound() {
        val (sink, channel) = bound(HostedAudioChannelFake(capacity = 128))
        sink.write(FloatArray(128), FloatArray(128), 128)
        val began = System.nanoTime()
        sink.write(FloatArray(128), FloatArray(128), 128)
        assertTrue(System.nanoTime() - began < 2_000_000_000L, "the write returns: the engine drops a stopped stream's queue")
        channel.stalled = true
        assertEquals(HostedDemand.Stalled, sink.awaitDemand(0), "and the thread is told to render nothing")
    }

    @Test
    fun theSinkAsksForItsOpeningItsRateItsReserveAndItsBlockAndClosesItsChannelOnce() {
        val channel = HostedAudioChannelFake().apply { streamRate = 44_100 }
        val engine = HostedAudioEngineFake(channel)
        val sink = EngineAudioSink(engine, blockFrames = 128, reserveFrames = 96)
        sink.bind(1, 44_100)
        assertEquals(HostedDemand.Render, sink.awaitDemand(0))
        assertEquals(listOf(1L, 44_100L, 96L, 128L), channel.awaited.single())
        sink.close()
        assertTrue(channel.closed)
        assertEquals(HostedDemand.Gone, sink.awaitDemand(0), "a closed sink wants nothing")
        assertEquals(1, engine.opened)
    }

    @Test
    fun aStreamCallingBackOnItsOwnThreadPlaysEveryRenderedBlockOnceInOrderAndIsNeverShortOnceStarted() {
        // The whole path: the output renders as the sink wants, the stream drains every 4 ms.
        val channel = HostedAudioChannelFake(callbackFrames = 192)
        val sink = EngineAudioSink(HostedAudioEngineFake(channel), blockFrames = 128, reserveFrames = 128)
        val instance = CountingInstance()
        val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 128)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.start(raisePriority = {}, ended = {})
        assertTrue(awaitUntil { channel.queue.size >= 320 }, "the reserve is built before the stream runs")
        repeat(75) {
            channel.callback()
            Thread.sleep(4)
        }
        output.close()
        val played = channel.played
        assertTrue(played.none { it.isNaN() }, "no callback was short: ${played.count { it.isNaN() }} frames lacking")
        assertEquals(List(played.size) { it.toFloat() }, played, "every rendered frame played once, in order")
    }

    @Test
    fun aWaitingNoteBringsOneBlockForwardItsWordsReachThePlugInAndASecondNoteBringsNoMore() {
        val channel = HostedAudioChannelFake(callbackFrames = 192)
        val sink = EngineAudioSink(HostedAudioEngineFake(channel), blockFrames = 128, reserveFrames = 128)
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 128)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.start(raisePriority = {}, ended = {})
        assertTrue(awaitUntil { channel.pushes == 3 }, "a callback and the reserve: three blocks, 384 frames")
        Thread.sleep(30)
        assertEquals(3, channel.pushes, "and no more while the stream takes nothing")
        channel.note(1, 0x20903C64)
        assertTrue(awaitUntil { channel.pushes == 4 }, "the note brings one block forward")
        assertTrue(awaitUntil { instance.handed.any { it == listOf(0x20903C64) } }, "carrying the note's words")
        channel.note(1, 0x20903E64)
        Thread.sleep(50)
        assertEquals(4, channel.pushes, "a second note brings no second block: 512 frames are queued, over 448")
        assertTrue(instance.handed.none { it == listOf(0x20903E64) }, "its words wait for the next block the stream wants")
        channel.callback()
        assertTrue(awaitUntil { instance.handed.any { it == listOf(0x20903E64) } })
        output.close()
    }

    @Test
    fun anOpeningClosedOrReplacedWhilePlayingEndsItsThreadAndQueuesNothingMore() {
        for (replaced in listOf(false, true)) {
            val channel = HostedAudioChannelFake(callbackFrames = 192)
            val sink = EngineAudioSink(HostedAudioEngineFake(channel), blockFrames = 128, reserveFrames = 128)
            val output = AapHostedSynthOutput(HostedSynthEngineFake(), blockFrames = 128)
            val instance = CountingInstance()
            output.connect(DexedPlugin, "[]", instance, sink)
            val endings = java.util.concurrent.atomic.AtomicInteger()
            output.start(raisePriority = {}, ended = { endings.incrementAndGet() })
            assertTrue(awaitUntil { channel.pushes == 3 })
            channel.callback()
            if (replaced) channel.open(Long.MAX_VALUE) else channel.closeOpening()
            assertTrue(awaitUntil { endings.get() == 1 }, "the thread is told its opening no longer plays")
            val pushes = channel.pushes
            channel.callback()
            Thread.sleep(30)
            assertEquals(pushes, channel.pushes, "nothing is queued after the opening ended")
            assertTrue(channel.queue.isEmpty(), "and what it had queued was dropped")
            output.close()
        }
    }

    @Test
    fun theNoteOffsOfTheReleaseReachThePlugInAfterTheSoundHasEnded() {
        // The engine queues the release words when the output is released; the sound then ends at the
        // stream, and the release rounds still take those words and hand them to the plug-in.
        val channel = HostedAudioChannelFake(callbackFrames = 192)
        val released = HostedSynthEngineFake()
        val engine = object : HostedSynthEngine by released {
            override fun release(serial: Long) {
                released.release(serial)
                channel.note(1, 0x20803C00)
            }
        }
        val sink = EngineAudioSink(HostedAudioEngineFake(channel), blockFrames = 128, reserveFrames = 128)
        val instance = HostedSynthInstanceFake()
        val output = AapHostedSynthOutput(engine, blockFrames = 128)
        output.connect(DexedPlugin, "[]", instance, sink)
        output.start(raisePriority = {}, ended = {})
        assertTrue(awaitUntil { channel.pushes == 3 })
        output.close()
        assertEquals(1, channel.fadedOut, "the sound ended at the stream")
        assertEquals(listOf(0x20803C00), instance.handed.last(), "and the Note Off reached the plug-in after it")
    }
}

/** An instance whose every frame is the count of frames it rendered before it. */
private class CountingInstance : HostedSynthInstance {
    private var next = 0f
    override val umpCapacityWords = 64
    override val presetNames = emptyList<String>()
    override fun addUmp(words: IntArray, offset: Int, count: Int) {}
    override fun process(left: FloatArray, right: FloatArray): Boolean {
        for (frame in left.indices) {
            left[frame] = next
            next += 1f
        }
        return true
    }
    override fun close() {}
}
