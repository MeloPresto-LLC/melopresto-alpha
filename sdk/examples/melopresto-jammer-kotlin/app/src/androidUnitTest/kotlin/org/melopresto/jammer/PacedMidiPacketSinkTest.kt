// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * A receiver's setup (96 messages, 288 bytes) handed to an Android USB MIDI port in one
 * burst arrived on the Mac cut after 259 bytes in 3 of 9 runs, with the port then open for
 * seconds: bytes beyond what the link holds were lost. The paced sink never lets more than
 * [PacedMidiPacketSink.BurstBytes] bytes run ahead of MIDI 1.0's own rate.
 */
class PacedMidiPacketSinkTest {
    private class Clock {
        var now = 1_000_000_000L
        val slept = mutableListOf<Long>()
        fun sleep(nanos: Long) { slept += nanos; now += nanos }
    }

    private class Recorder(private val clock: Clock) : RealtimePacketSink {
        val at = mutableListOf<Pair<Long, Int>>()
        override fun send(packet: ByteArray) = send(packet, false)
        override fun send(packet: ByteArray, afterNoteOn: Boolean) { at += clock.now to packet.size }
        override fun close() {}
    }

    @Test
    fun aSetupLongerThanTheBurstIsHandedOverNoFasterThanTheLineTakesIt() {
        val clock = Clock()
        val port = Recorder(clock)
        val sink = PacedMidiPacketSink(port, nanoTime = { clock.now }, sleepNanos = clock::sleep)
        repeat(96) { sink.send(byteArrayOf(0xB0.toByte(), 101, 0)) }
        assertEquals(96, port.at.size, "every message is sent, whole")
        val start = port.at.first().first
        // Bytes handed over by each moment never exceed the burst plus what the line has taken since the start.
        var handed = 0
        for ((time, size) in port.at) {
            handed += size
            val taken = (time - start) / 320_000L
            assertTrue(handed <= PacedMidiPacketSink.BurstBytes + taken + 3, "at ${time - start} ns, $handed bytes handed over")
        }
        assertEquals(42, port.at.count { it.first == start }, "the first 126 bytes go at once")
        assertEquals((288 - 128) * 320_000L, port.at.last().first - start, "the rest follow at the line's rate: 51.2 ms")
        assertEquals(128 * 320_000L, sink.nanosUntilSent(), "the 128 bytes still ahead of the line when the last goes")
    }

    @Test
    fun aChordOfSixteenNotesWithTheirBendsGoesAtOnce() {
        val clock = Clock()
        val port = Recorder(clock)
        val sink = PacedMidiPacketSink(port, nanoTime = { clock.now }, sleepNanos = clock::sleep)
        repeat(16) { sink.send(byteArrayOf(0xE1.toByte(), 0, 64)); sink.send(byteArrayOf(0x91.toByte(), 62, 115), afterNoteOn = false) }
        assertTrue(clock.slept.isEmpty(), "96 bytes are within the burst: a played chord is never held back")
    }

    @Test
    fun aMarkedPacketKeepsItsMark() {
        val clock = Clock()
        val marks = mutableListOf<Boolean>()
        val port = object : RealtimePacketSink {
            override fun send(packet: ByteArray) = send(packet, false)
            override fun send(packet: ByteArray, afterNoteOn: Boolean) { marks += afterNoteOn }
            override fun close() {}
        }
        val sink = PacedMidiPacketSink(port, nanoTime = { clock.now }, sleepNanos = clock::sleep)
        sink.send(byteArrayOf(0x91.toByte(), 62, 115))
        sink.send(byteArrayOf(0xE1.toByte(), 0, 64), afterNoteOn = true)
        assertEquals(listOf(false, true), marks)
    }
}
