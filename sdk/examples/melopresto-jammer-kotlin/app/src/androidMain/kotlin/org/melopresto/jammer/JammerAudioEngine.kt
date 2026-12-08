// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.Context
import android.util.Log

class JammerAudioEngine private constructor(
    initialHandle: Long,
) {
    // All native calls and the handle itself are guarded by [nativeLock]:
    // destroy() zeroes the handle under the lock, so no caller — including the
    // MeloSim debug-bridge worker thread — can start a native call against a
    // freed handle. @Volatile is belt-and-braces for any future unguarded read.
    private val nativeLock = Any()

    @Volatile
    private var handle: Long = initialHandle

    companion object {
        private const val LogTag = "JammerAudioEngine"

        /**
         * The MeloPresto Sound library the app ships in its APK (Android
         * application package): every temperament, body and MeloPresto Sound
         * file of `Sounds/library/` as one JSON text, written by the Gradle task
         * `writeMeloSoundLibraryAsset`. The engine compiles no library file in
         * (KERN-014) and makes no sound from this text: it reads it for facts
         * alone (the temperaments a stated tuning may belong to, and the
         * tuning free play starts in). MeloPresto Synth, in its own process,
         * reads its own copy.
         */
        internal const val SoundLibraryAsset = "melo_sound_library.json"
        private var loadAttempted = false
        private var loaded = false

        fun create(context: Context): JammerAudioEngine? {
            if (!ensureLoaded()) {
                return null
            }
            return try {
                // Read on the caller's thread at start-up, never on the audio thread.
                val libraryJson = context.assets.open(SoundLibraryAsset).bufferedReader().use { it.readText() }
                val handle = nativeCreate(context.applicationContext, libraryJson)
                if (handle == 0L) {
                    null
                } else {
                    JammerAudioEngine(handle)
                }
            } catch (error: Throwable) {
                Log.w(LogTag, "Native MeloPresto Jammer audio unavailable", error)
                null
            }
        }

        /**
         * Test-only: an engine whose native handle is already gone, i.e. the
         * state after destroy(). Host JVM tests use it to prove every entry
         * point short-circuits before reaching a native call.
         */
        internal fun inertForTest(): JammerAudioEngine = JammerAudioEngine(0L)

        @Synchronized
        private fun ensureLoaded(): Boolean {
            if (!loadAttempted) {
                loaded = try {
                    System.loadLibrary("melopresto_jammer_engine")
                    true
                } catch (error: Throwable) {
                    Log.w(LogTag, "Unable to load melopresto_jammer_engine", error)
                    false
                }
                loadAttempted = true
            }
            return loaded
        }

        @JvmStatic
        private external fun nativeTakePerformanceJson(handle: Long, polledNs: Long): String

        @JvmStatic
        private external fun nativeAudioRouteJson(handle: Long): String

        @JvmStatic
        private external fun nativeMidiPortOpenJson(handle: Long, name: String, version: String, route: String, transport: String, profilesJson: String, receiverJson: String): String

        @JvmStatic
        private external fun nativeMidiPortRoutesJson(name: String, version: String, route: String, transport: String, profilesJson: String): String

        @JvmStatic
        private external fun nativeMidiPortTakeJson(handle: Long): String

        @JvmStatic
        private external fun nativeMidiPortCloseJson(handle: Long): String

        @JvmStatic
        private external fun nativeHostedSynthOpenJson(handle: Long, serial: Long, packageName: String, pluginId: String, versionName: String, versionCode: Long, hasMidi2Port: Boolean, profilesJson: String): String

        @JvmStatic
        private external fun nativeHostedChannelOpen(handle: Long): Long

        @JvmStatic
        private external fun nativeHostedChannelClose(channel: Long)

        @JvmStatic
        private external fun nativeHostedStreamRate(handle: Long): Int

        @JvmStatic
        private external fun nativeHostedChannelTake(channel: Long, serial: Long, words: IntArray): Int

        @JvmStatic
        private external fun nativeHostedChannelPlay(channel: Long, serial: Long, rate: Int, left: FloatArray, right: FloatArray, frames: Int): Long

        @JvmStatic
        private external fun nativeHostedChannelFadeOut(channel: Long, serial: Long)

        @JvmStatic
        private external fun nativeHostedChannelAwait(channel: Long, serial: Long, rate: Int, reserveFrames: Int, blockFrames: Int, timeoutNanos: Long): Long

        @JvmStatic
        private external fun nativeHostedSynthRelease(handle: Long, serial: Long)

        @JvmStatic
        private external fun nativeHostedSynthClose(handle: Long, serial: Long): Long

        @JvmStatic
        private external fun nativePrepareSnapshotJson(handle: Long, snapshotJson: String, tuningPresetsJson: String, referenceIdentitiesJson: String): String
        @JvmStatic
        private external fun nativeNotePitchLabelsJson(handle: Long, notesJson: String): String?

        /** States no Reference Pitch: for a snapshot with no prepared states whose preparer knows only its tuning. */
        internal const val NoStatedReferences = "{\"initial\":null,\"presets\":[]}"
        @JvmStatic
        private external fun nativeSelectTuningPreset(handle: Long, index: Int, capturedNs: Long): Boolean

        @JvmStatic
        private external fun nativeCreate(context: Context, libraryJson: String): Long

        @JvmStatic
        private external fun nativeDestroy(handle: Long)

        @JvmStatic
        private external fun nativeStart(handle: Long): Int

        @JvmStatic
        private external fun nativeStop(handle: Long)

        @JvmStatic
        private external fun nativeAllOff(handle: Long)

        @JvmStatic
        private external fun nativeSilenceNow(handle: Long)

        @JvmStatic
        private external fun nativeTransposeReferenceByLatticeInterval(
            handle: Long,
            deltaNPer: Int,
            deltaNGen: Int,
            capturedNs: Long,
        ): Boolean

        @JvmStatic
        private external fun nativeShiftDeltaFromDo0(nPer: Int, nGen: Int): Long

        @JvmStatic
        private external fun melo_jammer_audio_note_on_2032(handle: Long, note: Int, velocity: Float, capturedNs: Long)

        @JvmStatic
        private external fun melo_jammer_audio_note_off_2032(handle: Long, note: Int, capturedNs: Long)

        @JvmStatic
        private external fun nativeSubmitMotionSample(
            handle: Long,
            timestampNs: Long,
            valid: Boolean,
            qw: Float,
            qx: Float,
            qy: Float,
            qz: Float,
            screenQuarterTurns: Int,
        )

        @JvmStatic
        private external fun nativeSetShiftActive(handle: Long, active: Boolean)

        @JvmStatic
        private external fun nativeLessonClick(handle: Long, accent: Boolean)

        @JvmStatic
        private external fun nativeBlueAxisConsonanceCue(handle: Long): Boolean

        @JvmStatic
        private external fun nativeHostedHeldNotesEnded(handle: Long): Long

        @JvmStatic
        private external fun nativeMotionExpressionSnapshotJson(handle: Long): String
    }

    /**
     * Runs [block] with the live native handle while holding the engine lock,
     * or returns null if the engine has been destroyed. Every native call
     * routes through here so destroy() cannot free the Rust-side handle while
     * another thread (the debug bridge server, a sensor callback) is mid-call.
     */
    internal fun <R> withNativeHandle(block: (Long) -> R): R? = synchronized(nativeLock) {
        val current = handle
        if (current == 0L) null else block(current)
    }

    fun start(): Boolean = withNativeHandle { nativeStart(it) } == 0

    fun stop() {
        withNativeHandle { nativeStop(it) }
    }

    fun destroy() {
        synchronized(nativeLock) {
            val current = handle
            if (current != 0L) {
                nativeAllOff(current)
                nativeStop(current)
                nativeDestroy(current)
                handle = 0L
            }
        }
    }

    internal fun takePerformanceJson(): String? = withNativeHandle { nativeTakePerformanceJson(it, System.nanoTime()) }
    /** The engine's MIDI port output; see [JammerMidiPortOutput]. Rust selects the mode and forms every byte. */
    internal val midiPort: MidiPortEngine = object : MidiPortEngine {
        override fun openJson(name: String, version: String, route: String, transport: String, profilesJson: String, receiverJson: String): String =
            checkNotNull(withNativeHandle { nativeMidiPortOpenJson(it, name, version, route, transport, profilesJson, receiverJson) }) {"Phone audio is unavailable"}
        override fun routesJson(name: String, version: String, route: String, transport: String, profilesJson: String): String =
            nativeMidiPortRoutesJson(name, version, route, transport, profilesJson)
        override fun takeJson(): String = withNativeHandle { nativeMidiPortTakeJson(it) } ?: "[]"
        override fun closeJson(): String = withNativeHandle { nativeMidiPortCloseJson(it) } ?: "[]"
    }
    /** The engine's hosted synthesizer output; see [AapHostedSynthOutput]. Rust selects the mode and forms every word. */
    internal val hostedSynth: HostedSynthEngine = object : HostedSynthEngine {
        override fun openJson(serial: Long, plugin: HostedSynthPlugin, profilesJson: String): String =
            checkNotNull(withNativeHandle {
                nativeHostedSynthOpenJson(it, serial, plugin.measuredPackageName, plugin.pluginId, plugin.versionName, plugin.versionCode, plugin.hasMidi2Port, profilesJson)
            }) {"Phone audio is unavailable"}
        override fun release(serial: Long) { withNativeHandle { nativeHostedSynthRelease(it, serial) } }
        override fun close(serial: Long): Long = withNativeHandle { nativeHostedSynthClose(it, serial) } ?: 0L
    }
    /**
     * The output stream's side of the hosted synthesizer's audio; see
     * [EngineAudioSink]. A channel's calls go straight to the engine, past
     * this class's lock: the channel holds the engine's hosted state alive
     * until it is closed, whatever happens to the handle meanwhile.
     */
    internal val hostedAudio: HostedAudioEngine = object : HostedAudioEngine {
        override fun streamRate(): Int = withNativeHandle { nativeHostedStreamRate(it) } ?: 0
        override fun openChannel(): HostedAudioChannel? =
            withNativeHandle { nativeHostedChannelOpen(it) }?.takeIf { it != 0L }?.let(::NativeHostedAudioChannel)
    }

    private class NativeHostedAudioChannel(private var channel: Long) : HostedAudioChannel {
        override fun take(serial: Long, into: IntArray): Int = nativeHostedChannelTake(channel, serial, into)
        override fun play(serial: Long, rate: Int, left: FloatArray, right: FloatArray, frames: Int): Long =
            nativeHostedChannelPlay(channel, serial, rate, left, right, frames)
        override fun await(serial: Long, rate: Int, reserveFrames: Int, blockFrames: Int, timeoutNanos: Long): Long =
            nativeHostedChannelAwait(channel, serial, rate, reserveFrames, blockFrames, timeoutNanos)
        override fun fadeOut(serial: Long) = nativeHostedChannelFadeOut(channel, serial)
        override fun close() {
            val open = channel
            channel = 0L
            if (open != 0L) nativeHostedChannelClose(open)
        }
    }
    internal fun audioRouteJson(): String = checkNotNull(withNativeHandle { nativeAudioRouteJson(it) }) {"Phone audio is unavailable"}

    fun allOff() {
        withNativeHandle { nativeAllOff(it) }
    }

    fun silenceNow() {
        withNativeHandle { nativeSilenceNow(it) }
    }

    fun transposeReferenceByLatticeInterval(delta: ShiftTransposeDelta,capturedNs:Long=System.nanoTime()): Boolean =
        withNativeHandle { nativeTransposeReferenceByLatticeInterval(it, delta.nPer, delta.nGen,capturedNs) } == true

    fun shiftDeltaFromDo0(button: JammerButton): ShiftTransposeDelta? {
        if (!ensureLoaded()) {
            return null
        }
        val packed = nativeShiftDeltaFromDo0(button.nPer, button.nGen)
        if (packed == Long.MIN_VALUE) {
            return null
        }
        return ShiftTransposeDelta(nPer = (packed shr 32).toInt(), nGen = packed.toInt())
    }

    fun selectTuningPreset(index: Int, capturedNs: Long): Boolean =
        withNativeHandle { nativeSelectTuningPreset(it, index, capturedNs) } == true

    /**
     * Prepares the sound for [snapshotJson] and its bank of prepared tunings.
     * [referenceIdentitiesJson] states which pitch each Reference Pitch is,
     * which a tuning's frequency does not state:
     * `{"initial": identity or null, "presets": [identity, …]}`, one identity
     * per prepared tuning, each a pitch name and the key changes made since
     * (`{"initial":{"step","alter","octave"},"displacement":{"nPer","nGen"}}`).
     * With no initial identity the engine keeps the name in use when the
     * Reference Pitch frequency is unchanged, and otherwise has none.
     */
    fun prepareSnapshotJson(
        snapshotJson: String,
        tuningPresetsJson: String = "[]",
        referenceIdentitiesJson: String = NoStatedReferences,
    ): String = synchronized(nativeLock) {
        check(handle != 0L) { "Phone audio is unavailable" }
        nativePrepareSnapshotJson(handle, snapshotJson, tuningPresetsJson, referenceIdentitiesJson)
    }

    /**
     * The name of the pitch each of [buttons] sounds now, such as `F♯4`. A
     * button with no entry has no pitch name: the Reference Pitch has none,
     * or no conventional name spells that pitch. Rust keeps the Reference
     * Pitch's name and the Kernel spells every name; the UI only draws them.
     * Null when the engine is gone.
     */
    fun notePitchLabels(buttons: List<JammerButton>): Map<JammerButton, String>? {
        val reply = withNativeHandle { handle ->
            val notes = org.json.JSONArray()
            for (button in buttons) {
                notes.put(button.nPer)
                notes.put(button.nGen)
            }
            nativeNotePitchLabelsJson(handle, notes.toString())
        } ?: return null
        val labels = org.json.JSONArray(reply)
        if (labels.length() != buttons.size) {
            return null
        }
        val named = HashMap<JammerButton, String>(buttons.size)
        for ((index, button) in buttons.withIndex()) {
            if (!labels.isNull(index)) {
                named[button] = labels.getString(index)
            }
        }
        return named
    }

    fun noteOn2032(note: Int, velocity: Float, capturedNs: Long = System.nanoTime()) {
        if (note >= 0) {
            withNativeHandle { melo_jammer_audio_note_on_2032(it, note, velocity, capturedNs) }
        }
    }

    fun noteOff2032(note: Int, capturedNs: Long = System.nanoTime()) {
        if (note >= 0) {
            withNativeHandle { melo_jammer_audio_note_off_2032(it, note, capturedNs) }
        }
    }

    internal fun submitMotionSample(sample: JammerMotionSampleHolder) {
        if (suppressLiveMotionForDebug()) return
        submitMotionSample(
            timestampNs = sample.timestampNs,
            valid = sample.valid,
            qw = sample.qw,
            qx = sample.qx,
            qy = sample.qy,
            qz = sample.qz,
            screenQuarterTurns = sample.screenQuarterTurns,
        )
    }

    internal fun submitMotionSample(
        timestampNs: Long,
        valid: Boolean,
        qw: Float,
        qx: Float,
        qy: Float,
        qz: Float,
        screenQuarterTurns: Int,
    ) {
        withNativeHandle {
            nativeSubmitMotionSample(it, timestampNs, valid, qw, qx, qy, qz, screenQuarterTurns)
        }
    }

    internal fun setShiftActive(active: Boolean) {
        withNativeHandle { nativeSetShiftActive(it, active) }
    }

    /**
     * One click of a lesson's metronome ([accent] for a bar's first beat).
     * The engine makes this sound itself, on its output stream: it is no
     * note, so it is never sent to a synthesizer or a MIDI destination and
     * never recorded, and it sounds whether or not a synthesizer can.
     */
    fun lessonClick(accent: Boolean) {
        withNativeHandle { nativeLessonClick(it, accent) }
    }

    /**
     * Whether the Blue Axis vibration cue applies now: a Blue Note is held and
     * the axis is at or very close to a just-intonation landing. Rust decides
     * both facts and knows nothing about vibration; the UI only reads this.
     */
    fun blueAxisConsonanceCue(): Boolean =
        withNativeHandle { nativeBlueAxisConsonanceCue(it) } == true

    /** How many times the hosted synthesizer's held notes were ended because it fell behind. */
    fun hostedHeldNotesEnded(): Long = withNativeHandle { nativeHostedHeldNotesEnded(it) } ?: 0L

    fun realtimeMotionSnapshotJson(): String =
        withNativeHandle { nativeMotionExpressionSnapshotJson(it) }
            ?: "{\"arousal\":0,\"blue_axis\":0,\"motion_vibrato_intensity\":0,\"tremolo_intensity\":0}"
}
