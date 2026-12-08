// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

import java.io.File
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class LessonCoreTest {
    @Test
    fun parsesTheThreeRealEasyLessons() {
        val songs = loadRealSongs()
        assertEquals(
            listOf("C Major Scale Drill", "Mary Had a Little Lamb", "Twinkle, Twinkle, Little Star"),
            songs.map { it.title }.sorted(),
        )
        assertEquals(81, songs.sumOf { it.notes.size })
        assertEquals(listOf(13, 26, 42), songs.map { it.notes.size }.sorted())
        assertTrue(songs.all { it.beatsPerBar == 4 && it.beatUnit == 4 })
        assertTrue(songs.all { it.notes.first().onsetMs == 0 })
        assertTrue(songs.all { song -> song.notes.all { it.octave == 0 } })
    }

    @Test
    fun derivesPlaybackSnapshotFromCanonicalSongHistory() {
        val source = songDir().resolve("CMajor_Scale_Drill.melosong").readText()
        val authored = org.json.JSONObject(source)
        assertFalse(authored.getJSONArray("state_map").getJSONObject(0).has("snapshot"))
        val snapshot = org.json.JSONObject(LessonSongParser.parse(source).snapshotJson)
        val tuning = snapshot.getJSONObject("tuning")
        assertEquals(700.0, tuning.getDouble("generator_cents"), absoluteTolerance = 0.000001)
        assertEquals(1200.0, tuning.getDouble("period_cents"), absoluteTolerance = 0.000001)
        assertEquals(293.6647679174, tuning.getDouble("reference_tone_hz"), absoluteTolerance = 0.000001)
        assertEquals(1, snapshot.getInt("revision"))
        assertTrue(snapshot.has("definition") && snapshot.has("fingerprint"))
        authored.getJSONObject("reference_timeline").getJSONObject("initial").put("step", "H")
        assertTrue(kotlin.runCatching { LessonSongParser.parse(authored.toString()) }.isFailure)
    }

    @Test
    fun rejectsUnsupportedSongShapes() {
        val valid = songDir().resolve("CMajor_Scale_Drill.melosong").readText()
        assertNotNull(LessonSongParser.parse(valid))
        assertFailsMessage("song.format_version.unsupported") {
            val changed=org.json.JSONObject(valid).put("format_version",2)
            LessonSongParser.parse(changed.toString())
        }
        assertFailsMessage("time_signature") {
            val changed=org.json.JSONObject(valid)
            changed.getJSONArray("tempo_map").getJSONObject(0).put("numerator",3)
            LessonSongParser.parse(changed.toString())
        }
        assertFailsMessage("easy") {
            val changed=org.json.JSONObject(valid)
            changed.getJSONArray("arrangements").getJSONObject(0).put("level","hard")
            LessonSongParser.parse(changed.toString())
        }
        assertFailsMessage("first onset") {
            val changed=org.json.JSONObject(valid)
            changed.getJSONArray("notes").getJSONObject(0).put("onset_us",1000)
            LessonSongParser.parse(changed.toString())
        }
    }

    @Test
    fun preservesIdealBeatMathForNinetyBpm() {
        val song = loadSong("CMajor_Scale_Drill.melosong")
        val timeline = LessonTimeline(song)
        assertEquals(666.6666667, timeline.beatMs, absoluteTolerance = 0.0001)
        val maxError = song.notes.zipWithNext().maxOf { (left, right) ->
            val gap = right.onsetMs - left.onsetMs
            abs(gap - kotlin.math.round(gap / timeline.beatMs) * timeline.beatMs)
        }
        assertTrue(maxError <= 1.0, "max grid error $maxError should stay within one millisecond")
        assertEquals(listOf(1, 2, 3, 4), timeline.countInDigits())
    }

    @Test
    fun clickScheduleRunsFromCountInThroughFinalBar() {
        val song = loadSong("CMajor_Scale_Drill.melosong")
        val timeline = LessonTimeline(song)
        val clicks = timeline.clickSchedule()
        assertEquals(-2666.6666667, clicks.first().timeMs, absoluteTolerance = 0.01)
        assertTrue(clicks.first().accent)
        assertEquals(10000.0, clicks.last().timeMs, absoluteTolerance = 0.01)
        assertTrue(clicks.count { it.accent } >= 4)
        assertEquals(1, timeline.clicksBetween(-2667, -2666).size)
        assertTrue(timeline.clicksBetween(-2666, -2666).isEmpty())
        assertEquals(1, timeline.clicksBetween(-1, 0).size)
    }

    @Test
    fun approachCueAppearsOneBeatAheadAndLocksAtOnset() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val timeline = LessonTimeline(song)
        assertTrue(timeline.approachCuesAt(-601.0).isEmpty())
        val cuesAtFirstOnset = timeline.approachCuesAt(0.0)
        val first = cuesAtFirstOnset.first { it.noteIndex == 0 }
        assertEquals(0, first.noteIndex)
        assertEquals("Mi₀", first.targetLabel)
        assertEquals(1.0, first.progress, absoluteTolerance = 0.0001)
        val secondStart = cuesAtFirstOnset.map { it.noteIndex }
        assertTrue(1 in secondStart, "the second note should start its approach as the first locks")
    }

    @Test
    fun firstTargetCuePulsesOnEveryCountInBeat() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val session = LessonSession(song)
        val firstBeatCue = session.cuesAt(-2400).single()
        assertEquals(0, firstBeatCue.noteIndex)
        assertEquals("Mi₀", firstBeatCue.targetLabel)
        assertEquals(0.0, firstBeatCue.progress, absoluteTolerance = 0.0001)
        assertEquals(0.5, session.cuesAt(-2100).single().progress, absoluteTolerance = 0.0001)
        assertEquals(0.0, session.cuesAt(-1800).single().progress, absoluteTolerance = 0.0001)
    }

    @Test
    fun judgmentWindowIsInclusiveAndWrongTapsAreIgnored() {
        val song = loadSong("Twinkle_Twinkle.melosong")
        val timeline = LessonTimeline(song, hitWindowMs = 150)
        val first = song.notes.first()
        val cueStart = timeline.cueStartMs(first)
        assertFalse(timeline.judge(first, first.targetLabel, cueStart - 1))
        assertTrue(timeline.judge(first, first.targetLabel, cueStart))
        assertTrue(timeline.judge(first, first.targetLabel, 0))
        assertTrue(timeline.judge(first, first.targetLabel, 150))
        assertFalse(timeline.judge(first, first.targetLabel, 151))
        assertFalse(timeline.judge(first, "So₀", 0))
    }

    @Test
    fun defaultJudgmentWindowIsGenerousButStillExpiresBeforeNextBeat() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val timeline = LessonTimeline(song)
        val first = song.notes.first()
        assertEquals(-600, timeline.cueStartMs(first))
        assertFalse(timeline.judge(first, first.targetLabel, -601))
        assertTrue(timeline.judge(first, first.targetLabel, -600))
        assertTrue(timeline.judge(first, first.targetLabel, 350))
        assertFalse(timeline.judge(first, first.targetLabel, 351))
        assertTrue(timeline.missExpiryMs(first) < song.notes[1].onsetMs)
    }

    @Test
    fun sessionAcceptsFirstNoteInsideEarlyWindow() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val session = LessonSession(song)
        assertNull(session.tap("Mi₀", -700), "far count-in taps should stay unjudged")

        val hit = session.tap("Mi₀", -600)

        assertNotNull(hit)
        assertEquals(0, hit.noteIndex)
        assertEquals(100, session.snapshot().score)
        assertEquals(1, session.snapshot().nextNoteIndex)
    }

    @Test
    fun sessionCanHitNextNoteAfterSkippingMissedPreviousNote() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val session = LessonSession(song)

        val hit = session.tap("Re₀", 300)

        assertNotNull(hit)
        assertEquals(1, hit.noteIndex)
        assertEquals(100, session.snapshot().score)
        assertEquals(2, session.snapshot().nextNoteIndex)
        assertEquals(1, session.snapshot().streak)
    }

    @Test
    fun sessionScoresStreaksMissesResultsAndRetry() {
        val song = loadSong("Mary_Had_a_Little_Lamb.melosong")
        val session = LessonSession(song)
        assertEquals(LessonPhase.CountIn, session.snapshot().phase)
        assertNull(session.tap("Mi₀", -700), "far count-in tap should sound in UI but stay unjudged")
        assertEquals(0, session.snapshot().score)
        session.advanceTo(0)
        assertEquals(LessonPhase.Playing, session.snapshot().phase)
        assertNull(session.tap("Do₀", 0), "wrong tap should be ignored")
        assertEquals(0, session.snapshot().score)
        val hit = session.tap("Mi₀", 0)
        assertNotNull(hit)
        assertTrue(hit.hit)
        assertEquals(100, session.snapshot().score)
        assertEquals(1, session.snapshot().streak)
        session.advanceTo(951)
        assertEquals(0, session.snapshot().streak)
        session.advanceTo(LessonTimeline(song).completionTimeMs())
        assertEquals(LessonPhase.Results, session.snapshot().phase)
        session.retry()
        assertEquals(LessonSnapshot(LessonPhase.CountIn, 0, 0, 0, 0, song.notes.size, 0), session.snapshot())
    }

    private fun loadRealSongs(): List<LessonSong> =
        songDir().listFiles { file -> file.extension == "melosong" }!!
            .sortedBy { it.name }
            .map { LessonSongParser.parse(it.readText(), it.name) }

    private fun loadSong(name: String): LessonSong =
        songDir().resolve(name).let { LessonSongParser.parse(it.readText(), it.name) }

    private fun songDir(): File {
        val userDir = checkNotNull(System.getProperty("user.dir")) { "user.dir missing" }
        var current = File(userDir).absoluteFile
        repeat(8) {
            val songs = current.resolve("../../Songs").canonicalFile
            if (songs.isDirectory) return songs
            current = checkNotNull(current.parentFile) { "Songs directory not found from $userDir" }
        }
        error("Songs directory not found from $userDir")
    }

    private fun assertFailsMessage(fragment: String, block: () -> Unit) {
        val error = kotlin.runCatching(block).exceptionOrNull()
        assertNotNull(error, "Expected failure containing $fragment")
        assertTrue(error.message?.contains(fragment) == true, "Expected '${error.message}' to contain '$fragment'")
    }
}

private fun assertEquals(expected: Double, actual: Double, absoluteTolerance: Double) {
    assertTrue(abs(expected - actual) <= absoluteTolerance, "expected $expected +/- $absoluteTolerance, got $actual")
}
