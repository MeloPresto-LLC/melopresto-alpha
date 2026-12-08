// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package org.melopresto.jammer

import kotlinx.cinterop.ByteVar
import kotlinx.cinterop.CPointer
import kotlinx.cinterop.toKString
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import kotlinx.cinterop.IntVar
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import cnames.structs.MeloIosAudio
import melo_ios_kernel.melo_ios_audio_all_off
import melo_ios_kernel.melo_ios_audio_create
import melo_ios_kernel.melo_ios_audio_destroy
import melo_ios_kernel.melo_ios_audio_midi_port_close_json
import melo_ios_kernel.melo_ios_audio_midi_port_open_json
import melo_ios_kernel.melo_ios_audio_midi_port_options_json
import melo_ios_kernel.melo_ios_audio_midi_port_routes_json
import melo_ios_kernel.melo_ios_audio_midi_port_take_json
import melo_ios_kernel.melo_ios_audio_score_open_json
import melo_ios_kernel.melo_ios_audio_score_status_json
import melo_ios_kernel.melo_ios_audio_score_close
import melo_ios_kernel.melo_ios_audio_note_off
import melo_ios_kernel.melo_ios_audio_process_controls
import melo_ios_kernel.melo_ios_audio_note_on
import melo_ios_kernel.melo_ios_audio_start
import melo_ios_kernel.melo_ios_audio_stop
import melo_ios_kernel.melo_ios_audio_string_free
import melo_ios_kernel.melo_ios_audio_auv3_open_json
import melo_ios_kernel.melo_ios_audio_auv3_take
import melo_ios_kernel.melo_ios_audio_auv3_release
import melo_ios_kernel.melo_ios_audio_auv3_close
import melo_ios_kernel.melo_ios_audio_submit_motion_sample
import melo_ios_kernel.melo_ios_audio_set_shift_active
import melo_ios_kernel.melo_ios_audio_blue_axis_consonance_cue
import melo_ios_kernel.melo_ios_audio_motion_expression_snapshot_json
import melo_ios_kernel.melo_ios_audio_silence_now
import melo_ios_kernel.melo_ios_audio_shift_delta_from_do0
import melo_ios_kernel.melo_ios_audio_transpose_reference
import melo_ios_kernel.melo_ios_audio_select_tuning_preset
import melo_ios_kernel.melo_ios_audio_note_pitch_labels_json
import melo_ios_kernel.melo_ios_audio_prepare_snapshot_json

/** Native output lifecycle and Rust-projected MIDI port calls for the iOS app. */
class IosAudioOutput(libraryJson: String) {
    private var handle: CPointer<MeloIosAudio>? = melo_ios_audio_create(libraryJson)
    private val hostedWords = IntArray(4096)

    init {
        require(handle != null) { "MeloPresto Sound library or iOS audio output could not be opened" }
    }

    fun openScoreJson(address: String): String = ownedString(melo_ios_audio_score_open_json(requireHandle(), address))

    fun scoreStatusJson(): String = ownedString(melo_ios_audio_score_status_json(requireHandle()))

    fun closeScore() = melo_ios_audio_score_close(requireHandle())

    fun start(): Boolean = melo_ios_audio_start(requireHandle()) == 0

    fun stop(): Boolean = melo_ios_audio_stop(requireHandle()) == 0

    fun processControls() = melo_ios_audio_process_controls(requireHandle())

    fun noteOn(note: Int, velocity: Float, capturedNs: Long) {
        if (note >= 0) melo_ios_audio_note_on(requireHandle(), note.toUShort(), velocity, capturedNs.toULong())
    }

    fun noteOff(note: Int, capturedNs: Long) {
        if (note >= 0) melo_ios_audio_note_off(requireHandle(), note.toUShort(), capturedNs.toULong())
    }

    fun allOff() = melo_ios_audio_all_off(requireHandle())

    fun silenceNow() = melo_ios_audio_silence_now(requireHandle())

    fun shiftDeltaFromDo0(nPer: Int, nGen: Int): ShiftTransposeDelta? = memScoped {
        val deltaPer = alloc<IntVar>()
        val deltaGen = alloc<IntVar>()
        if (melo_ios_audio_shift_delta_from_do0(nPer, nGen, deltaPer.ptr, deltaGen.ptr) == 0.toUByte()) null
        else ShiftTransposeDelta(deltaPer.value, deltaGen.value)
    }

    fun transposeReference(delta: ShiftTransposeDelta, capturedNs: Long): Boolean =
        melo_ios_audio_transpose_reference(requireHandle(), delta.nPer, delta.nGen, capturedNs.toULong()) != 0.toUByte()

    fun selectTuningPreset(index: Int, capturedNs: Long): Boolean =
        melo_ios_audio_select_tuning_preset(requireHandle(), index, capturedNs.toULong()) != 0.toUByte()

    fun notePitchLabelsJson(flatPositionsJson: String): String =
        ownedString(melo_ios_audio_note_pitch_labels_json(requireHandle(), flatPositionsJson))

    fun prepareSnapshotJson(snapshotJson: String, presetsJson: String, referenceNamesJson: String): String =
        ownedString(melo_ios_audio_prepare_snapshot_json(requireHandle(), snapshotJson, presetsJson, referenceNamesJson))

    fun submitMotionSample(
        timestampNs: Long,
        valid: Boolean,
        qw: Float,
        qx: Float,
        qy: Float,
        qz: Float,
        screenQuarterTurns: Int,
    ) = melo_ios_audio_submit_motion_sample(
        requireHandle(), timestampNs, if (valid) 1.toUByte() else 0.toUByte(),
        qw, qx, qy, qz, screenQuarterTurns.toUByte(),
    )

    fun setShiftActive(active: Boolean) = melo_ios_audio_set_shift_active(requireHandle(), if (active) 1.toUByte() else 0.toUByte())

    fun blueAxisConsonanceCue(): Boolean = melo_ios_audio_blue_axis_consonance_cue(requireHandle()) != 0.toUByte()

    fun motionExpressionSnapshotJson(): String = ownedString(melo_ios_audio_motion_expression_snapshot_json(requireHandle()))

    fun openAuv3Json(
        serial: Long,
        componentId: String,
        componentVersion: Int,
        takesMidiBytes: Boolean,
        takesUniversalMidiPackets: Boolean,
        profilesJson: String,
    ): String = ownedString(melo_ios_audio_auv3_open_json(
        requireHandle(), serial.toULong(), componentId, componentVersion.toUInt(),
        if (takesMidiBytes) 1.toUByte() else 0.toUByte(),
        if (takesUniversalMidiPackets) 1.toUByte() else 0.toUByte(), profilesJson,
    ))

    /** Framed ordered UMP words from the shared projector. */
    fun takeAuv3Words(serial: Long): IntArray {
        val count = hostedWords.usePinned { pinned ->
            melo_ios_audio_auv3_take(requireHandle(), serial.toULong(), pinned.addressOf(0), hostedWords.size.toULong())
        }
        return hostedWords.copyOf(count.toInt())
    }

    fun releaseAuv3(serial: Long) = melo_ios_audio_auv3_release(requireHandle(), serial.toULong())

    fun closeAuv3(serial: Long): Long = melo_ios_audio_auv3_close(requireHandle(), serial.toULong()).toLong()

    fun openMidiPortJson(
        name: String,
        version: String,
        route: String,
        transport: String,
        profilesJson: String,
        receiverJson: String,
    ): String = ownedString(melo_ios_audio_midi_port_open_json(requireHandle(), name, version, route, transport, profilesJson, receiverJson))

    fun takeMidiPortJson(): String = ownedString(melo_ios_audio_midi_port_take_json(requireHandle()))

    fun closeMidiPortJson(): String = ownedString(melo_ios_audio_midi_port_close_json(requireHandle()))

    fun close() {
        val value = handle ?: return
        allOff()
        melo_ios_audio_stop(value)
        melo_ios_audio_destroy(value)
        handle = null
    }

    private fun requireHandle(): CPointer<MeloIosAudio> = requireNotNull(handle) { "iOS audio output is closed" }

    companion object {
        fun midiPortRoutesJson(name: String, version: String, route: String, transport: String, profilesJson: String): String =
            ownedString(melo_ios_audio_midi_port_routes_json(name, version, route, transport, profilesJson))

        fun midiPortOptionsJson(profilesJson: String): String =
            ownedString(melo_ios_audio_midi_port_options_json(profilesJson))

        private fun ownedString(pointer: CPointer<ByteVar>?): String {
            require(pointer != null) { "The Rust MIDI port request failed" }
            return try {
                pointer.toKString()
            } finally {
                melo_ios_audio_string_free(pointer)
            }
        }
    }
}

/** App-level destination for canonical events; Swift may forward them to a selected host. */
interface IosNoteEventSink : JammerShiftPort {
    fun onNoteOn(note: Int, velocity: Float, capturedNs: Long)
    fun onNoteOff(note: Int, capturedNs: Long)
    fun onAllOff()
    fun setPlayModeActive(active: Boolean)
}
