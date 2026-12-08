// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

import org.melopresto.jammer.uniffi.songStateSnapshotJson
import org.melopresto.jammer.uniffi.songValidateJson
import org.melopresto.jammer.uniffi.noteClassDisplayLabel
import org.melopresto.jammer.uniffi.noteNameDisplayLabel
import org.melopresto.jammer.uniffi.octaveNumber
import org.json.JSONObject
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

data class LessonSong(
    val songId: String,
    val title: String,
    val tempoBpm: Int,
    val beatsPerBar: Int,
    val beatUnit: Int,
    val notes: List<LessonNote>,
    val snapshotJson: String,
)

data class LessonNote(
    val index: Int,
    val onsetMs: Int,
    val durationMs: Int,
    val solfa: String,
    val octave: Int,
    val velocity: Int,
    val targetLabel: String,
    val nPer: Int,
    val nGen: Int,
)

data class LessonClick(val timeMs: Double, val accent: Boolean)

data class LessonApproachCue(
    val noteIndex: Int,
    val targetLabel: String,
    val progress: Double,
)

data class LessonJudgment(
    val noteIndex: Int,
    val hit: Boolean,
    val score: Int,
    val streak: Int,
    val finished: Boolean,
)

enum class LessonPhase {
    CountIn,
    Playing,
    Results,
}

data class LessonSnapshot(
    val phase: LessonPhase,
    val score: Int,
    val streak: Int,
    val bestStreak: Int,
    val hits: Int,
    val total: Int,
    val nextNoteIndex: Int,
)

/** Canonical Rust reader followed by this lesson flow's explicit capabilities.
 * The sequential lesson assessment is intentionally separate from game scoring. */
object LessonSongParser {
    fun parse(json: String, sourceName: String = "lesson"): LessonSong {
        val root = JSONObject(songValidateJson(json))
        val tempos = root.getJSONArray("tempo_map")
        require(tempos.length() == 1) { "This lesson flow requires one tempo in $sourceName" }
        val tempo = tempos.getJSONObject(0)
        require(tempo.getInt("numerator") == 4 && tempo.getInt("denominator") == 4) {
            "time_signature must be [4, 4] in $sourceName"
        }
        val bpm = tempo.getDouble("bpm")
        require(bpm == bpm.toInt().toDouble()) { "This lesson flow requires a whole-number tempo in $sourceName" }
        val states = root.getJSONArray("state_map")
        require(states.length() == 1 && !states.getJSONObject(0).getBoolean("require_gesture")) {
            "This lesson flow does not support musical-state changes"
        }
        require(root.getJSONArray("backing").length() == 0) { "This lesson flow does not support recorded backing" }
        val arrangements = root.getJSONArray("arrangements")
        require(arrangements.length() == 1 && arrangements.getJSONObject(0).getString("level") == "easy") {
            "easy must be the only difficulty in $sourceName"
        }
        val selected = arrangements.getJSONObject(0).getJSONArray("event_ids")
        val ids = (0 until selected.length()).map { selected.getString(it) }.toSet()
        val events = root.getJSONArray("notes")
        require(ids.size == events.length()) { "This lesson flow requires all notes in its easy arrangement" }
        val notes = (0 until events.length()).map { index ->
            val event = events.getJSONObject(index)
            val point = event.getJSONObject("note")
            val solfa = noteClassDisplayLabel(point.getInt("n_gen"), "melo-canonical-solfa")
            val octave = octaveNumber(point.getInt("n_per"), point.getInt("n_gen"))
            require(solfa in SupportedSolfa && octave == 0) { "This lesson flow requires supported octave-0 targets in $sourceName" }
            val onset = event.getLong("onset_us")
            val duration = event.getLong("duration_us")
            require(onset % 1000 == 0L && duration % 1000 == 0L) { "This lesson flow requires exact millisecond timing" }
            LessonNote(index,(onset / 1000).toInt(),(duration / 1000).toInt(),solfa,octave,(event.getDouble("strength")*127).roundToInt(),
                noteNameDisplayLabel(point.getInt("n_per"), point.getInt("n_gen"), "melo-canonical-solfa"),
                point.getInt("n_per"), point.getInt("n_gen"))
        }
        require(notes.first().onsetMs == 0) { "first onset must be 0 in $sourceName" }
        require(notes.zipWithNext().all { (a,b) -> a.onsetMs + a.durationMs <= b.onsetMs }) {
            "This sequential lesson flow does not support chords or overlapping notes"
        }
        return LessonSong(root.getString("song_id"),root.getString("title"),bpm.toInt(),4,4,notes,songStateSnapshotJson(json, 0u))
    }
}

private const val DefaultHitWindowMs = 350

class LessonTimeline(private val song: LessonSong, private val hitWindowMs: Int = DefaultHitWindowMs) {
    val beatMs: Double = if (song.tempoBpm > 0) 60000.0 / song.tempoBpm else 0.0

    fun countInDigits(): List<Int> = (1..song.beatsPerBar).toList()

    fun clickSchedule(): List<LessonClick> {
        if (song.notes.isEmpty() || beatMs <= 0.0) {
            return emptyList()
        }
        val firstClick = -song.beatsPerBar * beatMs
        val barMs = song.beatsPerBar * beatMs
        val finalBarStart = floor(song.notes.last().onsetMs / barMs) * barMs
        val finalClick = finalBarStart + (song.beatsPerBar - 1) * beatMs
        val clickCount = ((finalClick - firstClick) / beatMs).roundToInt() + 1
        return (0 until clickCount).map { index ->
            val time = firstClick + index * beatMs
            LessonClick(timeMs = time, accent = index % song.beatsPerBar == 0)
        }
    }

    fun clicksBetween(previousMs: Int, currentMs: Int): List<LessonClick> {
        if (currentMs <= previousMs) {
            return emptyList()
        }
        return clickSchedule().filter { click ->
            click.timeMs > previousMs && click.timeMs <= currentMs
        }
    }

    fun approachCuesAt(nowMs: Double): List<LessonApproachCue> =
        song.notes.mapNotNull { note ->
            val start = cueStartMs(note).toDouble()
            val end = note.onsetMs.toDouble()
            if (nowMs < start || nowMs > end) {
                null
            } else {
                val progress = if (beatMs > 0.0) (nowMs - start) / beatMs else 1.0
                LessonApproachCue(
                    noteIndex = note.index,
                    targetLabel = note.targetLabel,
                    progress = min(1.0, max(0.0, progress)),
                )
            }
        }

    fun cueStartMs(note: LessonNote): Int = (note.onsetMs - beatMs).roundToInt()

    fun judge(note: LessonNote, tappedLabel: String, tapTimeMs: Int): Boolean =
        tappedLabel == note.targetLabel && tapTimeMs in cueStartMs(note)..(note.onsetMs + hitWindowMs)

    fun missExpiryMs(note: LessonNote): Int = note.onsetMs + hitWindowMs + 1

    fun completionTimeMs(): Int =
        song.notes.lastOrNull()?.let { missExpiryMs(it) } ?: 0
}

class LessonSession(private val song: LessonSong, hitWindowMs: Int = DefaultHitWindowMs) {
    val notes: List<LessonNote> get() = song.notes
    val timeline = LessonTimeline(song, hitWindowMs)
    private var score = 0
    private var streak = 0
    private var bestStreak = 0
    private var hits = 0
    private var nextNoteIndex = 0
    private var phase = LessonPhase.CountIn

    fun snapshot(): LessonSnapshot =
        LessonSnapshot(phase, score, streak, bestStreak, hits, song.notes.size, nextNoteIndex)

    fun cuesAt(timeMs: Int): List<LessonApproachCue> =
        countInPulseCueAt(timeMs) ?: timeline.approachCuesAt(timeMs.toDouble())

    private fun countInPulseCueAt(timeMs: Int): List<LessonApproachCue>? {
        if (timeMs >= 0 || timeline.beatMs <= 0.0) {
            return null
        }
        val firstNote = song.notes.firstOrNull() ?: return emptyList()
        val countInStart = -song.beatsPerBar * timeline.beatMs
        if (timeMs < countInStart) {
            return null
        }
        val beatProgress = ((timeMs - countInStart) % timeline.beatMs) / timeline.beatMs
        return listOf(
            LessonApproachCue(
                noteIndex = firstNote.index,
                targetLabel = firstNote.targetLabel,
                progress = min(1.0, max(0.0, beatProgress)),
            ),
        )
    }

    fun countInDigitAt(timeMs: Int): Int? {
        if (timeMs >= 0 || timeline.beatMs <= 0.0) {
            return null
        }
        val countInStart = -(song.beatsPerBar * timeline.beatMs)
        if (timeMs < countInStart) {
            return null
        }
        val index = ((timeMs - countInStart) / timeline.beatMs).toInt()
        return (index + 1).takeIf { it in 1..song.beatsPerBar }
    }

    fun targetForButton(label: String): LessonNote? =
        song.notes.getOrNull(nextNoteIndex)?.takeIf { it.targetLabel == label }

    fun nextTarget(): LessonNote? = song.notes.getOrNull(nextNoteIndex)

    fun tap(targetLabel: String, timeMs: Int): LessonJudgment? {
        advanceTo(timeMs)
        val judgedIndex = (nextNoteIndex until song.notes.size)
            .firstOrNull { index -> timeline.judge(song.notes[index], targetLabel, timeMs) }
            ?: return null
        val note = song.notes[judgedIndex]
        if (judgedIndex > nextNoteIndex) {
            streak = 0
        }
        score += 100
        streak += 1
        bestStreak = maxOf(bestStreak, streak)
        hits += 1
        nextNoteIndex = judgedIndex + 1
        val finished = nextNoteIndex >= song.notes.size
        if (finished) {
            phase = LessonPhase.Results
        }
        return LessonJudgment(note.index, hit = true, score, streak, finished)
    }

    fun advanceTo(timeMs: Int) {
        if (timeMs >= 0) {
            phase = LessonPhase.Playing
        }
        while (nextNoteIndex < song.notes.size && timeMs >= timeline.missExpiryMs(song.notes[nextNoteIndex])) {
            nextNoteIndex += 1
            streak = 0
        }
        if (song.notes.isNotEmpty() && nextNoteIndex >= song.notes.size && timeMs >= timeline.completionTimeMs()) {
            phase = LessonPhase.Results
        }
    }

    fun retry() {
        score = 0
        streak = 0
        bestStreak = 0
        hits = 0
        nextNoteIndex = 0
        phase = LessonPhase.CountIn
    }

    fun abortToMenu() {
        retry()
    }
}

private val SupportedSolfa = setOf("Do", "Re", "Mi", "Fa", "So", "La", "Ti")
