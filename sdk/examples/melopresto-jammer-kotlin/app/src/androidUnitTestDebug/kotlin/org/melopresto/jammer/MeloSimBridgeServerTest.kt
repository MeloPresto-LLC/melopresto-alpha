// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import org.json.JSONObject
import kotlin.test.Test
import kotlin.test.assertEquals

class MeloSimBridgeServerTest {
    @Test
    fun validSetParamF32RoutesToNativeCall() {
        val native = FakeBridgeNative()
        val response = JSONObject(
            MeloSimBridgeRouter(native).route(
                """{"type":"set_param_f32","protocol":"$MeloSimBridgeProtocol","seq":7,"id":"tuning.generator_cents","value":700.25}""",
            ),
        )
        assertEquals("ack", response.getString("type"))
        assertEquals(7L, response.getLong("seq"))
        assertEquals("tuning.generator_cents" to 700.25f, native.lastF32)
    }

    @Test
    fun validSetParamBoolRoutesToNativeCall() {
        val native = FakeBridgeNative()
        val response = JSONObject(
            MeloSimBridgeRouter(native).route(
                """{"type":"set_param_bool","protocol":"$MeloSimBridgeProtocol","seq":11,"id":"motion.axis.vibrato.active","value":true}""",
            ),
        )
        assertEquals("ack", response.getString("type"))
        assertEquals(11L, response.getLong("seq"))
        assertEquals("motion.axis.vibrato.active" to true, native.lastBool)
    }

    /**
     * The commands that only drove the sound of the engine's former synthesizer are gone: a
     * client that still sends one is told the message type is unknown, and a sound
     * parameter's identifier is refused as unknown.
     */
    @Test
    fun theCommandsThatOnlyDroveASynthesizersSoundAreUnknown() {
        val router = MeloSimBridgeRouter(FakeBridgeNative())
        for (message in listOf(
            """{"type":"set_instrument","protocol":"$MeloSimBridgeProtocol","seq":8,"name":"Dulcimer"}""",
            """{"type":"set_body_model","protocol":"$MeloSimBridgeProtocol","seq":9,"value":"CELLO"}""",
            """{"type":"set_param_string","protocol":"$MeloSimBridgeProtocol","seq":10,"id":"exciter.mode","value":"continuous"}""",
        )) {
            val response = JSONObject(router.route(message))
            assertEquals("error", response.getString("type"), message)
            assertEquals("BAD_VALUE", response.getString("code"), message)
            assertEquals("unknown message type", response.getString("message"), message)
        }
        val sound = JSONObject(router.route("""{"type":"set_param_f32","protocol":"$MeloSimBridgeProtocol","seq":11,"id":"fx.reverb.mix","value":0.25}"""))
        assertEquals("BAD_ID", sound.getString("code"))
    }

    @Test
    fun aTuningSnapshotRoutesItsNumbersToTheNativeCall() {
        val native = FakeBridgeNative()
        val value = """{"temperament":"syntonic","generator_cents":697.07,"period_cents":1200,"reference_tone":146.832,"prime_limit":2,"tone_diamond":{"x":51.8,"y":-43}}"""
        val response = JSONObject(
            MeloSimBridgeRouter(native).route("""{"type":"set_tuning_snapshot","protocol":"$MeloSimBridgeProtocol","seq":12,"id":"tuning.snapshot","value":$value}"""),
        )
        assertEquals("ack", response.getString("type"))
        assertEquals(listOf("tuning.snapshot", "syntonic", 697.07f, 1200f, 146.832f, 2f, 51.8f, -43f), native.lastTuning)
    }

    @Test
    fun theStatusCodesAreTheEnginesOwn() {
        // `BridgeStatus` in engine/src/jammer_audio.rs: the same names at the same numbers.
        assertEquals(
            listOf("OK" to 0, "BAD_HANDLE" to 1, "BAD_ID" to 2, "BAD_VALUE" to 3, "QUEUE_FULL" to 4, "UNSUPPORTED" to 5, "INTERNAL_ERROR" to 6),
            BridgeStatusCode.entries.map { it.name to it.code },
        )
        val engine = java.io.File("../engine/src/jammer_audio.rs").readText()
        val declared = Regex("""enum BridgeStatus \{([^}]*)\}""").find(engine)!!.groupValues[1]
        val codes = Regex("""(\w+) = (\d+)""").findAll(declared).map { it.groupValues[1].uppercase() to it.groupValues[2].toInt() }.toList()
        assertEquals(BridgeStatusCode.entries.map { it.name.replace("_", "") to it.code }, codes)
    }

    @Test
    fun malformedJsonProducesErrorEnvelope() {
        val response = JSONObject(MeloSimBridgeRouter(FakeBridgeNative()).route("{"))
        assertEquals("error", response.getString("type"))
        assertEquals("BAD_VALUE", response.getString("code"))
    }

    @Test
    fun unknownIdProducesBadIdError() {
        val response = JSONObject(
            MeloSimBridgeRouter(FakeBridgeNative()).route(
                """{"type":"set_param_f32","protocol":"$MeloSimBridgeProtocol","seq":9,"id":"unknown.param","value":0.25}""",
            ),
        )
        assertEquals("error", response.getString("type"))
        assertEquals("BAD_ID", response.getString("code"))
    }

    @Test
    fun replacedClientUsesCloseCode4001() {
        val server = MeloSimBridgeServer(8787, FakeBridgeNative())
        assertEquals(MeloSimBridgeReplacedClientCloseCode, server.debugReplacedClientCloseCode(hasActiveClient = true))
    }

    @Test
    fun latencyTapRoutesToNativeCallAndCarriesItsReply() {
        val native = FakeBridgeNative()
        val router = MeloSimBridgeRouter(native)
        val started = JSONObject(router.route("""{"type":"latency_tap","protocol":"$MeloSimBridgeProtocol","seq":3,"command":"start","name":"run_1"}"""))
        assertEquals("ack", started.getString("type"))
        assertEquals("start" to "run_1", native.lastTap)
        val stopped = JSONObject(router.route("""{"type":"latency_tap","protocol":"$MeloSimBridgeProtocol","seq":4,"command":"stop","name":""}"""))
        assertEquals(0L, stopped.getJSONObject("value").getLong("dropped_samples"))
        val refused = JSONObject(router.route("""{"type":"latency_tap","protocol":"$MeloSimBridgeProtocol","seq":5,"command":"stop","name":""}"""))
        assertEquals("BAD_VALUE", refused.getString("code"))
        assertEquals("the latency tap does not run", refused.getString("message"))
    }

    @Test
    fun playSeriesRoutesItsSpecificationAndReportsARefusal() {
        val native = FakeBridgeNative()
        val router = MeloSimBridgeRouter(native)
        val value = """{"name":"s1","points":[[0,0],[0,1]],"count":4,"period_ms":125,"hold_ms":60,"velocity":0.9}"""
        val started = JSONObject(router.route("""{"type":"play_series","protocol":"$MeloSimBridgeProtocol","seq":8,"value":$value}"""))
        assertEquals("ack", started.getString("type"))
        assertEquals(4, native.lastSeries?.getInt("count"))
        val refused = JSONObject(router.route("""{"type":"play_series","protocol":"$MeloSimBridgeProtocol","seq":9,"value":$value}"""))
        assertEquals("a series already plays", refused.getString("message"))
        val missing = JSONObject(router.route("""{"type":"play_series","protocol":"$MeloSimBridgeProtocol","seq":10}"""))
        assertEquals("BAD_VALUE", missing.getString("code"))
    }

    @Test
    fun prepareSnapshotRoutesItsStateAndReportsARefusal() {
        val native = FakeBridgeNative()
        val router = MeloSimBridgeRouter(native)
        val prepared = JSONObject(router.route("""{"type":"prepare_snapshot","protocol":"$MeloSimBridgeProtocol","seq":11,"value":{"revision":9}}"""))
        assertEquals("ack", prepared.getString("type"))
        assertEquals(9, prepared.getJSONObject("value").getInt("revision"))
        assertEquals(9, JSONObject(native.lastSnapshot!!).getInt("revision"))
        val refused = JSONObject(router.route("""{"type":"prepare_snapshot","protocol":"$MeloSimBridgeProtocol","seq":12,"value":{"revision":0}}"""))
        assertEquals("BAD_VALUE", refused.getString("code"))
        assertEquals("stale", refused.getString("message"))
        val missing = JSONObject(router.route("""{"type":"prepare_snapshot","protocol":"$MeloSimBridgeProtocol","seq":13}"""))
        assertEquals("BAD_VALUE", missing.getString("code"))
    }

    @Test
    fun aSeriesScheduleIsOrderedAndCyclesItsNotes() {
        val events = latencySeriesSchedule(notes = listOf(10, 11, 12), count = 4, periodNs = 125_000_000L, holdNs = 60_000_000L)
        assertEquals(8, events.size)
        assertEquals(listOf(10, 10, 11, 11, 12, 12, 10, 10), events.map { it.note })
        assertEquals(listOf(true, false, true, false, true, false, true, false), events.map { it.on })
        assertEquals(listOf(0L, 60_000_000L, 125_000_000L, 185_000_000L), events.take(4).map { it.atNs })
        // A hold longer than the period still releases each note after the next one starts, in time order.
        val overlapping = latencySeriesSchedule(notes = listOf(1, 2), count = 2, periodNs = 100L, holdNs = 150L)
        assertEquals(listOf(0L, 100L, 150L, 250L), overlapping.map { it.atNs })
        assertEquals(listOf(true, true, false, false), overlapping.map { it.on })
    }

    @Test
    fun hostedHangRoutesItsMillisecondsToTheNativeCall() {
        val native = FakeBridgeNative()
        val reply = JSONObject(MeloSimBridgeRouter(native).route("""{"type":"hosted_hang","protocol":"$MeloSimBridgeProtocol","seq":12,"ms":3000}"""))
        assertEquals("ack", reply.getString("type"))
        assertEquals(3000L, native.lastHang)
    }

    @Test
    fun aLessonClickRoutesItsAccentToTheNativeCall() {
        val native = FakeBridgeNative()
        val router = MeloSimBridgeRouter(native)
        assertEquals("ack", JSONObject(router.route("""{"type":"lesson_click","protocol":"$MeloSimBridgeProtocol","seq":13,"accent":true}""")).getString("type"))
        assertEquals("ack", JSONObject(router.route("""{"type":"lesson_click","protocol":"$MeloSimBridgeProtocol","seq":14}""")).getString("type"))
        assertEquals(listOf(true, false), native.clicks, "an accented click, then an ordinary one")
    }

    @Test
    fun scriptedMotionUsesTheSensorEntryPointAndCanBeReleased() {
        val native = FakeBridgeNative()
        val router = MeloSimBridgeRouter(native)
        val value = """{"quaternion":[1,0,0,0],"screen_quarter_turns":0}"""
        val reply = JSONObject(router.route("""{"type":"motion_sample","protocol":"$MeloSimBridgeProtocol","seq":20,"value":$value}"""))
        assertEquals("ack", reply.getString("type"))
        assertEquals(1.0, native.lastMotion!!.getJSONArray("quaternion").getDouble(0))
        assertEquals(0, native.lastMotion!!.getInt("screen_quarter_turns"))
        val release = JSONObject(router.route("""{"type":"motion_sample","protocol":"$MeloSimBridgeProtocol","seq":21,"value":{"release":true}}"""))
        assertEquals("ack", release.getString("type"))
        assertEquals(true, native.lastMotion!!.getBoolean("release"))
        val missing = JSONObject(router.route("""{"type":"motion_sample","protocol":"$MeloSimBridgeProtocol","seq":22}"""))
        assertEquals("BAD_VALUE", missing.getString("code"))
        val snapshot = JSONObject(router.route("""{"type":"motion_snapshot","protocol":"$MeloSimBridgeProtocol","seq":23}"""))
        assertEquals(0.25, snapshot.getJSONObject("value").getDouble("arousal"))
    }

    @Test
    fun serverBindIsLoopbackOnly() {
        val server = MeloSimBridgeServer(8787, FakeBridgeNative())
        assertEquals("127.0.0.1", server.debugBindHost())
    }
}

private class FakeBridgeNative : MeloSimBridgeNativeCalls {
    var lastF32: Pair<String, Float>? = null
    var lastBool: Pair<String, Boolean>? = null
    var lastTuning: List<Any>? = null
    var lastTap: Pair<String, String>? = null
    var lastSeries: JSONObject? = null
    var lastMotion: JSONObject? = null
    override fun motionSample(spec: JSONObject): String? { lastMotion = spec; return null }
    override fun motionSnapshot(): String = """{"arousal":0.25,"blue_axis":0,"motion_vibrato_intensity":0,"tremolo_intensity":0}"""
    var lastHang: Long? = null
    val clicks = mutableListOf<Boolean>()
    override fun lessonClick(accent: Boolean): Int { clicks += accent; return BridgeStatusCode.OK.code }
    override fun hangHostedSynth(millis: Long): Int { lastHang = millis; return BridgeStatusCode.OK.code }
    private var tapRuns = false

    override fun latencyTap(command: String, name: String): String {
        lastTap = command to name
        return when {
            command == "start" && !tapRuns -> { tapRuns = true; "{}" }
            command == "stop" && tapRuns -> { tapRuns = false; """{"dropped_records":0,"dropped_samples":0}""" }
            command == "stop" -> """{"error":"the latency tap does not run"}"""
            else -> """{"error":"the latency tap already runs"}"""
        }
    }

    var lastSnapshot: String? = null

    override fun prepareSnapshot(snapshotJson: String): String {
        lastSnapshot = snapshotJson
        return if (JSONObject(snapshotJson).getInt("revision") > 0) snapshotJson else """{"error":"stale"}"""
    }

    override fun playSeries(spec: JSONObject): String? {
        if (lastSeries != null) return "a series already plays"
        lastSeries = spec
        return null
    }

    override fun setParamF32(id: String, value: Float): Int {
        if (id != "tuning.generator_cents") {
            return BridgeStatusCode.BAD_ID.code
        }
        lastF32 = id to value
        return BridgeStatusCode.OK.code
    }

    override fun setParamBool(id: String, value: Boolean): Int {
        if (id != "motion.axis.vibrato.active") {
            return BridgeStatusCode.BAD_ID.code
        }
        lastBool = id to value
        return BridgeStatusCode.OK.code
    }

    override fun setTuningSnapshot(
        id: String,
        temperament: String,
        generatorCents: Float,
        periodCents: Float,
        referenceTone: Float,
        primeLimit: Float,
        toneDiamondX: Float,
        toneDiamondY: Float,
    ): Int {
        lastTuning = listOf(id, temperament, generatorCents, periodCents, referenceTone, primeLimit, toneDiamondX, toneDiamondY)
        return BridgeStatusCode.OK.code
    }

    override fun snapshotJson(): String =
        """{"type":"snapshot","protocol":"$MeloSimBridgeProtocol","seq":0,"values":{}}"""
}
