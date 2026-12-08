// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/**
 * What the debug bridge asks of the engine. Every call drives a fact the
 * engine states (the stated tuning, the stated arousal, which motion axes are
 * read) or a measurement; none sets a synthesizer's sound, which belongs to
 * the synthesizer.
 */
internal interface MeloSimBridgeNativeCalls {
    /** One number of the stated state: a tuning number (`tuning.…`) or `expression_axis.arousal`. Any other identifier is refused. */
    fun setParamF32(id: String, value: Float): Int
    fun setParamBool(id: String, value: Boolean): Int
    fun setTuningSnapshot(
        id: String,
        temperament: String,
        generatorCents: Float,
        periodCents: Float,
        referenceTone: Float,
        primeLimit: Float,
        toneDiamondX: Float,
        toneDiamondY: Float,
    ): Int

    /** The stated values as the engine last published them: the stated tuning, the stated arousal and the motion-axis switches. */
    fun snapshotJson(): String

    /**
     * Starts (`start`, with a [name]) or stops (`stop`) the latency tap of
     * MeloPresto Jammer's output stream. The reply is a JSON object:
     * `{"error": …}` on a refusal, otherwise what the tap reports.
     */
    fun latencyTap(command: String, name: String): String = "{\"error\":\"unsupported\"}"

    /**
     * Asks the engine for one lesson click ([accent] for a bar's first beat),
     * as a lesson does, so that a scripted check can find it in the output
     * stream's tap with a synthesizer playing and with none.
     */
    fun lessonClick(accent: Boolean): Int = BridgeStatusCode.UNSUPPORTED.code

    /** Makes the next block of the recorded hosted instance wait [millis] ms; see [requestHostedHang]. */
    fun hangHostedSynth(millis: Long): Int = BridgeStatusCode.UNSUPPORTED.code

    /** Starts a series of notes; see [LatencySeriesPlayer]. Returns null when it started, or why not. */
    fun playSeries(spec: org.json.JSONObject): String? = "unsupported"

    fun motionSample(spec: org.json.JSONObject): String? = "unsupported"
    fun motionSnapshot(): String = "{}"

    /**
     * Prepares the engine from a stated state (a snapshot's JSON), as a
     * lesson does, with no tuning bank and no stated Reference Pitch names.
     * Returns the snapshot the sound took, or `{"error": …}` on a refusal.
     */
    fun prepareSnapshot(snapshotJson: String): String = "{\"error\":\"unsupported\"}"
}

internal class MeloSimDebugBridgeNative(
    private val engine: JammerAudioEngine,
) : MeloSimBridgeNativeCalls {
    // Every call goes through engine.withNativeHandle so the bridge worker
    // thread can never race the UI thread's destroy(): after the engine is
    // destroyed these report BAD_HANDLE instead of touching freed memory.
    @Synchronized
    override fun setParamF32(id: String, value: Float): Int =
        engine.withNativeHandle { nativeSetParamF32(it, id, value) }
            ?: BridgeStatusCode.BAD_HANDLE.code

    @Synchronized
    override fun setParamBool(id: String, value: Boolean): Int =
        engine.withNativeHandle { nativeSetParamBool(it, id, value) }
            ?: BridgeStatusCode.BAD_HANDLE.code

    @Synchronized
    override fun setTuningSnapshot(
        id: String,
        temperament: String,
        generatorCents: Float,
        periodCents: Float,
        referenceTone: Float,
        primeLimit: Float,
        toneDiamondX: Float,
        toneDiamondY: Float,
    ): Int =
        engine.withNativeHandle {
            nativeSetTuningSnapshot(
                it,
                id,
                temperament,
                generatorCents,
                periodCents,
                referenceTone,
                primeLimit,
                toneDiamondX,
                toneDiamondY,
            )
        } ?: BridgeStatusCode.BAD_HANDLE.code

    @Synchronized
    override fun snapshotJson(): String =
        engine.withNativeHandle { nativeSnapshotJson(it) } ?: "{}"

    override fun latencyTap(command: String, name: String): String = when (command) {
        "start" -> {
            val stem = latencyFolder().resolve(name)
            if (!name.matches(LatencyNamePattern)) {
                "{\"error\":\"a run name is 1 to 64 letters, digits, '-' or '_'\"}"
            } else {
                val refusal = nativeLatencyTapStart(stem.absolutePath)
                if (refusal.isEmpty()) "{\"stem\":${org.json.JSONObject.quote(stem.absolutePath)}}"
                else org.json.JSONObject().put("error", refusal).toString()
            }
        }
        "stop" -> nativeLatencyTapStop()
        else -> "{\"error\":\"the command is start or stop\"}"
    }

    override fun lessonClick(accent: Boolean): Int =
        engine.withNativeHandle {
            engine.lessonClick(accent)
            BridgeStatusCode.OK.code
        } ?: BridgeStatusCode.BAD_HANDLE.code

    override fun hangHostedSynth(millis: Long): Int {
        requestHostedHang(millis)
        return BridgeStatusCode.OK.code
    }

    override fun playSeries(spec: org.json.JSONObject): String? = LatencySeriesPlayer.start(engine, spec, latencyFolder())

    override fun motionSample(spec: org.json.JSONObject): String? = DebugMotionInput.submit(engine, spec)
    override fun motionSnapshot(): String = engine.realtimeMotionSnapshotJson() ?: "{}"

    @Synchronized
    override fun prepareSnapshot(snapshotJson: String): String =
        runCatching { engine.prepareSnapshotJson(snapshotJson) }
            .getOrElse { org.json.JSONObject().put("error", it.message ?: "refused").toString() }

    companion object {
        private val LatencyNamePattern = Regex("[A-Za-z0-9_-]{1,64}")

        /** The app's cache folder (Android sets `java.io.tmpdir` to it), where every latency run is written. */
        internal fun latencyFolder(): java.io.File =
            java.io.File(System.getProperty("java.io.tmpdir") ?: ".", "latency-tap").apply { mkdirs() }

        @JvmStatic
        private external fun nativeLatencyTapStart(stem: String): String

        @JvmStatic
        private external fun nativeLatencyTapStop(): String

        @JvmStatic
        private external fun nativeSetParamF32(handle: Long, id: String, value: Float): Int

        @JvmStatic
        private external fun nativeSetParamBool(handle: Long, id: String, value: Boolean): Int

        @JvmStatic
        private external fun nativeSetTuningSnapshot(
            handle: Long,
            id: String,
            temperament: String,
            generatorCents: Float,
            periodCents: Float,
            referenceTone: Float,
            primeLimit: Float,
            toneDiamondX: Float,
            toneDiamondY: Float,
        ): Int

        @JvmStatic
        private external fun nativeSnapshotJson(handle: Long): String
    }
}
