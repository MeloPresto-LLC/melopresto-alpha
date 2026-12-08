// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

private class RealtimeSessionFake : RealtimeSessionPort {
    val queue = ArrayDeque<String>()
    var releases = "[]"
    var resetCount = 0
    var disconnected = false
    var routeRequestImmediate = true
    override fun connect(route: String, mode: String) = Unit
    override fun requestRoute(route: String, mode: String) = routeRequestImmediate
    override fun takeNextJson() = queue.removeFirstOrNull()
    override fun resetJson(): String {
        resetCount += 1
        return releases.also { releases = "[]" }
    }
    override fun disconnect() { disconnected = true }
}

private class RealtimeSinkFake : RealtimePacketSink {
    val packets = mutableListOf<ByteArray>()
    val marks = mutableListOf<Boolean>()
    var closed = false
    override fun send(packet: ByteArray) { packets += packet; marks += false }
    override fun send(packet: ByteArray, afterNoteOn: Boolean) { packets += packet; marks += afterNoteOn }
    override fun close() { closed = true }
}

class RealtimeOutputTest {
    @Test
    fun pauseAndFocusLossReleaseNotesWithoutReplayingStaleMotion() {
        val session = RealtimeSessionFake()
        val sink = RealtimeSinkFake()
        val output = AndroidRealtimeOutput(session)
        output.connect("android-midi:1", "legacy_midi1_mpe", sink)
        session.releases = """[{"route":"android-midi:1","packets":[[128,60,0]]}]"""
        session.queue += """{"route":"android-midi:1","packets":[[176,1,99]]}"""
        output.reset()
        session.queue.clear()
        output.disconnect()
        assertEquals(listOf(listOf(-128, 60, 0)), sink.packets.map { it.map(Byte::toInt) })
        assertEquals(2, session.resetCount)
        assertTrue(session.disconnected)
    }

    @Test
    fun deferredDestinationSwitchSendsOldReleaseBeforeUsingNewSink() {
        val session = RealtimeSessionFake().apply { routeRequestImmediate = false }
        val oldSink = RealtimeSinkFake()
        val newSink = RealtimeSinkFake()
        val output = AndroidRealtimeOutput(session)
        output.connect("old", "legacy_midi1_basic", oldSink)
        assertFalse(output.requestRoute("new", "native_midi2", newSink))
        session.queue += """{"route":"old","packets":[[128,60,0]]}"""
        session.queue += """{"route":"new","packets":[[64,144,60,0]]}"""
        output.drain()
        assertEquals(listOf(-128, 60, 0), oldSink.packets.single().map(Byte::toInt))
        assertEquals(listOf(64, -112, 60, 0), newSink.packets.single().map(Byte::toInt))
        assertTrue(oldSink.closed)
    }

    @Test
    fun routeMismatchAndDisconnectedUseAreVisible() {
        val session = RealtimeSessionFake()
        val output = AndroidRealtimeOutput(session)
        val sink = RealtimeSinkFake()
        output.connect("expected", "legacy_midi1_basic", sink)
        session.queue += """{"route":"unexpected","packets":[[144,60,100]]}"""
        assertFailsWith<IllegalStateException> { output.drain() }
    }
}

private class MidiPortEngineFake : MidiPortEngine {
    var opened: List<String>? = null
    var openReply = """{"mode":"Mpe","route":"mpe","profile":"mpe-port","reason":"MIDI 1 and MPE are confirmed","setup":[{"bytes":[176,101,0],"after_note_on":false},{"bytes":[176,100,6],"after_note_on":false}],"receiver_in_effect":null,"receiver_decided_by":"user","receiver_stated":"{\"kind\":\"mpe_synthesizer\"}","stored_receiver_not_used":null}"""
    var refusal: String? = null
    val taken = ArrayDeque<String>()
    var closeReply = "[]"
    var closed = false
    override fun openJson(name: String, version: String, route: String, transport: String, profilesJson: String, receiverJson: String): String {
        refusal?.let { throw IllegalStateException(it) }
        opened = listOf(name, version, route, transport, profilesJson, receiverJson)
        return openReply
    }
    override fun routesJson(name: String, version: String, route: String, transport: String, profilesJson: String): String = "[]"
    override fun takeJson(): String = taken.removeFirstOrNull() ?: "[]"
    override fun closeJson(): String { closed = true; return closeReply }
}

class JammerMidiPortOutputTest {
    private val target = MidiPortTarget("MPE Synth", "2.0", "android-midi:7:MIDI1_BYTES", "MIDI1_BYTES")
    private fun RealtimeSinkFake.ints() = packets.map { it.map { byte -> byte.toInt() and 0xFF } }

    @Test
    fun oneNoteTravelsFromTheEngineToThePortInOrder() {
        val engine = MidiPortEngineFake()
        val sink = RealtimeSinkFake()
        val output = JammerMidiPortOutput(engine)
        val selection = output.connect(target, "[]", "", sink)
        assertEquals(MidiPortSelection("Mpe", "mpe", "mpe-port", "MIDI 1 and MPE are confirmed", null, decidedByPortName = false, receiverStated = """{"kind":"mpe_synthesizer"}""", storedReceiverNotUsed = null), selection)
        assertEquals(listOf("MPE Synth", "2.0", "android-midi:7:MIDI1_BYTES", "MIDI1_BYTES", "[]", ""), engine.opened)
        assertEquals(listOf(listOf(176, 101, 0), listOf(176, 100, 6)), sink.ints(), "the setup the selection states is sent first")
        // The engine states a Note On on member channel 2, then its bend; the app sends them as they come.
        engine.taken += """[{"bytes":[145,69,102],"after_note_on":false},{"bytes":[225,22,63],"after_note_on":true}]"""
        output.pump()
        output.pump()
        assertEquals(listOf(listOf(145, 69, 102), listOf(225, 22, 63)), sink.ints().drop(2))
        assertEquals(listOf(false, false, false, true), sink.marks, "the bend keeps its after_note_on mark as far as the port")
    }

    @Test
    fun closingReleasesHeldNotesBeforeTheSinkCloses() {
        val engine = MidiPortEngineFake().apply { closeReply = """[{"bytes":[129,69,0],"after_note_on":false}]""" }
        val sink = RealtimeSinkFake()
        val output = JammerMidiPortOutput(engine)
        output.connect(target, "[]", "", sink)
        output.close()
        assertEquals(listOf(129, 69, 0), sink.ints().last())
        assertTrue(engine.closed)
        assertTrue(sink.closed)
        output.pump()
        assertEquals(3, sink.packets.size, "nothing is sent after the close")
    }

    @Test
    fun aRefusedDestinationClosesItsSinkAndStatesTheReason() {
        val engine = MidiPortEngineFake().apply { refusal = "no MIDI 1.0 route for this port (mode Unavailable)" }
        val sink = RealtimeSinkFake()
        val output = JammerMidiPortOutput(engine)
        val error = runCatching { output.connect(target, "[]", "", sink) }.exceptionOrNull()
        assertTrue(error?.message.orEmpty().contains("no MIDI 1.0 route"))
        assertTrue(sink.closed)
        assertTrue(sink.packets.isEmpty())
    }

    @Test
    fun aNewDestinationFirstReleasesTheOldOne() {
        val engine = MidiPortEngineFake().apply { closeReply = """[{"bytes":[128,60,0],"after_note_on":false}]""" }
        val oldSink = RealtimeSinkFake()
        val newSink = RealtimeSinkFake()
        val output = JammerMidiPortOutput(engine)
        output.connect(target, "[]", "", oldSink)
        output.connect(target.copy(name = "Other Synth"), "[]", "", newSink)
        assertEquals(listOf(128, 60, 0), oldSink.ints().last())
        assertTrue(oldSink.closed)
        assertFalse(newSink.closed)
    }

    @Test
    fun theProfileFieldIsAbsentForADestinationWithNoProfile() {
        val engine = MidiPortEngineFake().apply {
            openReply = """{"mode":"KeyNumbers","route":"key_number_only","profile":null,"reason":"MIDI 1 is confirmed; no richer tuning facility is confirmed","setup":[],"receiver_in_effect":"{\"kind\":\"key_numbers_alone\"}","receiver_decided_by":"port_name","receiver_stated":"{\"kind\":\"nothing\"}","stored_receiver_not_used":null}"""
        }
        val selection = JammerMidiPortOutput(engine).connect(target, "[]", "", RealtimeSinkFake())
        assertEquals("key_number_only", selection.route)
        assertEquals(null, selection.profile)
    }

    @Test
    fun theReceiverFactsTheEngineStatesAreReadAsTheyCome() {
        val engine = MidiPortEngineFake().apply {
            openReply = """{"mode":"Mpe","route":"mpe","profile":"mpe-port","reason":"r","setup":[],""" +
                """"receiver_in_effect":"{\"kind\":\"profile\",\"profile_id\":\"mpe-port\"}","receiver_decided_by":"port_name","receiver_stated":"{\"kind\":\"nothing\"}","stored_receiver_not_used":"there is no receiver profile gone-port"}"""
        }
        val selection = JammerMidiPortOutput(engine).connect(target, "[]", """{"kind":"profile","profile_id":"gone-port"}""", RealtimeSinkFake())
        assertEquals("""{"kind":"profile","profile_id":"gone-port"}""", engine.opened?.last(), "the stored statement is handed to the engine as it is")
        assertEquals("""{"kind":"profile","profile_id":"mpe-port"}""", selection.receiverInEffect)
        assertTrue(selection.decidedByPortName)
        assertEquals("""{"kind":"nothing"}""", selection.receiverStated, "the port opened with nothing stated")
        assertEquals("there is no receiver profile gone-port", selection.storedReceiverNotUsed)
    }

    /** A port that records, in order, every packet written, each wait for delivery, and its close; sends take [sendMillis]. */
    private class RecordingPortFake(private val sendMillis: Long = 0, private val pendingNanos: Long = 0) : RealtimePacketSink {
        val log = java.util.Collections.synchronizedList(mutableListOf<String>())
        override fun send(packet: ByteArray) = send(packet, false)
        override fun send(packet: ByteArray, afterNoteOn: Boolean) {
            if (log.lastOrNull() == "close") throw java.io.IOException("the port is closed")
            log += packet.joinToString(" ") { "%02X".format(it.toInt() and 0xFF) }
            if (sendMillis > 0) Thread.sleep(sendMillis)
        }
        override fun nanosUntilSent(): Long = pendingNanos
        override fun close() { log += "close" }
    }

    @Test
    fun aCloseWaitsUntilThePortHasSentEveryByteBeforeClosingIt() {
        val engine = MidiPortEngineFake().apply { closeReply = """[{"bytes":[129,69,0],"after_note_on":false}]""" }
        val port = RecordingPortFake(pendingNanos = 92_160_000L)
        val waits = mutableListOf<Long>()
        val output = JammerMidiPortOutput(engine, waitNanos = { waits += it; port.log += "wait $it" })
        output.connect(target, "[]", "", port)
        output.close()
        assertEquals(listOf("B0 65 00", "B0 64 06", "81 45 00", "wait 92160000", "close"), port.log.toList(),
            "the setup and the releases are sent whole, and the port is closed only once they have left")
        assertEquals(listOf(92_160_000L), waits)
    }

    @Test
    fun theWaitForDeliveryIsBounded() {
        val port = RecordingPortFake(pendingNanos = 60_000_000_000L)
        val waits = mutableListOf<Long>()
        val output = JammerMidiPortOutput(MidiPortEngineFake(), waitNanos = { waits += it })
        output.connect(target, "[]", "", port)
        output.close()
        assertEquals(listOf(JammerMidiPortOutput.MaxDeliveryWaitNanos), waits)
        assertEquals("close", port.log.last())
    }

    @Test
    fun aCloseNeverFallsBetweenThePacketsOfOneBlock() {
        // A block such as a receiver's setup: a registered parameter selected, then its data entry, sixteen times.
        val block = (0 until 16).joinToString(",") { channel ->
            """{"bytes":[${176 + channel},101,0],"after_note_on":false},{"bytes":[${176 + channel},100,0],"after_note_on":false},{"bytes":[${176 + channel},6,48],"after_note_on":false}"""
        }
        val engine = MidiPortEngineFake().apply {
            openReply = openReply.replace(""""setup":[{"bytes":[176,101,0],"after_note_on":false},{"bytes":[176,100,6],"after_note_on":false}]""", """"setup":[]""")
            taken += "[$block]"
            closeReply = """[{"bytes":[128,60,0],"after_note_on":false}]"""
        }
        // Each send takes 6 ms, so the block takes longer than any bounded wait for the pump to stop.
        val port = RecordingPortFake(sendMillis = 6)
        val output = JammerMidiPortOutput(engine, waitNanos = {})
        output.connect(target, "[]", "", port)
        output.start()
        assertTrue(awaitUntil { port.log.size >= 2 }, "the pump is inside the block")
        output.close()
        val written = port.log.toList()
        assertEquals(48 + 2, written.size, "the whole block, the release and the close: $written")
        assertEquals("80 3C 00", written[48])
        assertEquals("close", written[49])
    }
}

class NativeMidiTransportTest {
    @Test fun fragmentedSysexKeepsItsOrderAlongsideNativeNotes() {
        val sink = RealtimeSinkFake()
        val packets = listOf(
            listOf(64, 144, 63, 0, 153, 153, 0, 0),
            listOf(48, 22, 125, 77, 101, 108, 111, 80),
            listOf(48, 38, 114, 101, 115, 116, 111, 76),
            listOf(48, 38, 1, 0, 0, 63, 1, 0),
            listOf(48, 38, 0, 0, 0, 0, 0, 0),
            listOf(48, 38, 0, 0, 1, 0, 0, 0),
            listOf(48, 38, 0, 0, 0, 0, 0, 0),
            listOf(48, 38, 124, 127, 127, 127, 15, 7),
            listOf(48, 53, 0, 0, 0, 0, 92, 0),
            listOf(64, 128, 63, 0, 0, 0, 0, 0),
        )
        val encoded = packets.joinToString(prefix = "[", postfix = "]") {
            "{\"bytes\":${it},\"after_note_on\":false}"
        }
        val engine = MidiPortEngineFake().apply {
            openReply = """{"mode":"Midi2","route":"midi2","profile":null,"reason":"confirmed","setup":[],"receiver_in_effect":null,"receiver_decided_by":"user","receiver_stated":"{}","stored_receiver_not_used":null}"""
            taken += encoded
        }
        val output = JammerMidiPortOutput(engine)
        output.connect(MidiPortTarget("UMP", "", "test:UMP", "UMP"), "[]", "{}", paceMidiDestination(sink, AndroidMidiTransport.UMP))
        assertTrue(output.pump())
        output.close()
        assertEquals(packets, sink.packets.map { p -> p.map { it.toInt() and 255 } })
        assertEquals(List(packets.size) { false }, sink.marks)
    }
    @Test fun nativePacketsKeepNetworkByteOrderAndDoNotUseMidi1CablePacing() {
        val sink = RealtimeSinkFake()
        val output = paceMidiDestination(sink, AndroidMidiTransport.UMP)
        assertTrue(output === sink)
        val pitch = byteArrayOf(0x40, 0x01, 0x45, 0x03, 0x8b.toByte(), 0, 0, 0)
        output.send(pitch, afterNoteOn = true)
        assertTrue(sink.packets.single().contentEquals(pitch))
        assertEquals(listOf(true), sink.marks)
        assertTrue(paceMidiDestination(RealtimeSinkFake(), AndroidMidiTransport.MIDI1_BYTES) is PacedMidiPacketSink)
    }
}
