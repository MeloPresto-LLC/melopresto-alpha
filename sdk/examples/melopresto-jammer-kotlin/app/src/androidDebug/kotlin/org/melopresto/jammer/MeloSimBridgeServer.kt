// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.util.Log
import org.java_websocket.WebSocket
import org.java_websocket.handshake.ClientHandshake
import org.java_websocket.server.WebSocketServer
import org.json.JSONException
import org.json.JSONObject
import java.net.InetSocketAddress

internal const val MeloSimBridgeProtocol = "melo.jammer.debug.param_bridge.v1"
internal const val MeloSimBridgeReplacedClientCloseCode = 4001
private const val MeloSimBridgeLogTag = "MeloSimBridge"

internal class MeloSimBridgeServer(
    port: Int,
    native: MeloSimBridgeNativeCalls,
) : WebSocketServer(InetSocketAddress("127.0.0.1", port)) {
    private val router = MeloSimBridgeRouter(native)
    private val clientLock = Any()
    private var activeClient: WebSocket? = null

    override fun onOpen(conn: WebSocket, handshake: ClientHandshake) {
        val replacedClient = synchronized(clientLock) {
            val previousClient = activeClient
            activeClient = conn
            previousClient
        }
        replacedClient?.close(
            MeloSimBridgeReplacedClientCloseCode,
            "replaced by newer MeloSim debug client",
        )
        conn.send(router.snapshot())
    }

    override fun onClose(conn: WebSocket, code: Int, reason: String, remote: Boolean) {
        synchronized(clientLock) {
            if (activeClient === conn) {
                activeClient = null
            }
        }
    }

    override fun onMessage(conn: WebSocket, message: String) {
        conn.send(router.route(message))
    }

    override fun onError(conn: WebSocket?, ex: Exception) {
        Log.w(MeloSimBridgeLogTag, "MeloSim bridge socket error", ex)
    }

    override fun onStart() {
        Log.i(MeloSimBridgeLogTag, "MeloSim bridge server started at ${address.hostString}:${port}")
    }

    internal fun debugBindHost(): String = address.hostString

    internal fun debugReplacedClientCloseCode(hasActiveClient: Boolean): Int? =
        if (hasActiveClient) MeloSimBridgeReplacedClientCloseCode else null
}

internal class MeloSimBridgeRouter(
    private val native: MeloSimBridgeNativeCalls,
) {
    fun snapshot(): String = native.snapshotJson()

    fun route(message: String): String {
        val json = try {
            JSONObject(message)
        } catch (_: JSONException) {
            return error(seq = 0, code = "BAD_VALUE", message = "malformed JSON")
        }
        val seq = json.optLong("seq", 0L)
        if (json.optString("protocol") != MeloSimBridgeProtocol) {
            return error(seq, "BAD_VALUE", "missing or unsupported protocol")
        }
        return when (json.optString("type")) {
            "set_param_f32" -> routeStatus(
                seq = seq,
                status = native.setParamF32(
                    id = json.optString("id"),
                    value = json.optDouble("value", Double.NaN).toFloat(),
                ),
            )
            "set_param_bool" -> {
                if (!json.has("value")) {
                    return error(seq, "BAD_VALUE", "missing Boolean value")
                }
                routeStatus(
                    seq = seq,
                    status = native.setParamBool(
                        id = json.optString("id"),
                        value = json.optBoolean("value"),
                    ),
                )
            }
            "set_tuning_snapshot" -> {
                val value = json.optJSONObject("value")
                    ?: return error(seq, "BAD_VALUE", "missing tuning snapshot value")
                val toneDiamond = value.optJSONObject("tone_diamond")
                    ?: return error(seq, "BAD_VALUE", "missing tone diamond")
                routeStatus(
                    seq = seq,
                    status = native.setTuningSnapshot(
                        id = json.optString("id"),
                        temperament = value.optString("temperament"),
                        generatorCents = value.optDouble("generator_cents", Double.NaN).toFloat(),
                        periodCents = value.optDouble("period_cents", Double.NaN).toFloat(),
                        referenceTone = value.optDouble("reference_tone", Double.NaN).toFloat(),
                        primeLimit = value.optDouble("prime_limit", Double.NaN).toFloat(),
                        toneDiamondX = toneDiamond.optDouble("x", Double.NaN).toFloat(),
                        toneDiamondY = toneDiamond.optDouble("y", Double.NaN).toFloat(),
                    ),
                )
            }
            "latency_tap" -> {
                val reply = JSONObject(native.latencyTap(json.optString("command"), json.optString("name")))
                if (reply.has("error")) error(seq, "BAD_VALUE", reply.getString("error"))
                else JSONObject(ack(seq)).put("value", reply).toString()
            }
            "lesson_click" -> routeStatus(seq, native.lessonClick(json.optBoolean("accent", false)))
            "hosted_hang" -> routeStatus(seq, native.hangHostedSynth(json.optLong("ms", 0L)))
            "play_series" -> {
                val value = json.optJSONObject("value") ?: return error(seq, "BAD_VALUE", "missing series value")
                val refusal = native.playSeries(value)
                if (refusal == null) ack(seq) else error(seq, "BAD_VALUE", refusal)
            }
            "motion_sample" -> {
                val value = json.optJSONObject("value") ?: return error(seq, "BAD_VALUE", "missing motion sample")
                val refusal = native.motionSample(value)
                if (refusal == null) ack(seq) else error(seq, "BAD_VALUE", refusal)
            }
            "motion_snapshot" -> JSONObject(ack(seq)).put("value", JSONObject(native.motionSnapshot())).toString()
            "prepare_snapshot" -> {
                val value = json.optJSONObject("value") ?: return error(seq, "BAD_VALUE", "missing snapshot value")
                val reply = JSONObject(native.prepareSnapshot(value.toString()))
                if (reply.has("error")) error(seq, "BAD_VALUE", reply.getString("error"))
                else JSONObject(ack(seq)).put("value", reply).toString()
            }
            else -> error(seq, "BAD_VALUE", "unknown message type")
        }
    }

    private fun routeStatus(seq: Long, status: Int): String {
        if (status == BridgeStatusCode.OK.code) {
            return ack(seq)
        }
        val code = BridgeStatusCode.fromCode(status)
        val message = when (code) {
            BridgeStatusCode.BAD_ID -> "unknown or unsupported parameter id"
            BridgeStatusCode.BAD_VALUE -> "bad parameter value"
            BridgeStatusCode.QUEUE_FULL -> "bridge queue is full"
            BridgeStatusCode.UNSUPPORTED -> "parameter is unsupported by this debug bridge"
            BridgeStatusCode.BAD_HANDLE -> "native audio handle is unavailable"
            BridgeStatusCode.INTERNAL_ERROR -> "internal bridge error"
            BridgeStatusCode.OK -> "ok"
        }
        return error(seq, code.name, message)
    }

    private fun ack(seq: Long): String = JSONObject()
        .put("type", "ack")
        .put("protocol", MeloSimBridgeProtocol)
        .put("seq", seq)
        .put("ok", true)
        .toString()

    private fun error(seq: Long, code: String, message: String): String = JSONObject()
        .put("type", "error")
        .put("protocol", MeloSimBridgeProtocol)
        .put("seq", seq)
        .put("ok", false)
        .put("code", code)
        .put("message", message)
        .toString()
}

internal enum class BridgeStatusCode(val code: Int) {
    OK(0),
    BAD_HANDLE(1),
    BAD_ID(2),
    BAD_VALUE(3),
    QUEUE_FULL(4),
    UNSUPPORTED(5),
    INTERNAL_ERROR(6);

    companion object {
        fun fromCode(code: Int): BridgeStatusCode =
            entries.firstOrNull { it.code == code } ?: INTERNAL_ERROR
    }
}
