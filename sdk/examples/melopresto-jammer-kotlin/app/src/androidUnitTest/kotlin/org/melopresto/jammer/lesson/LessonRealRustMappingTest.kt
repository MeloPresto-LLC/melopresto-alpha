// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.lesson

import org.junit.Assume.assumeTrue
import org.melopresto.jammer.uniffi.dtf0NoteForPeriodGenerator
import org.melopresto.jammer.uniffi.noteNameDisplayLabel
import org.melopresto.jammer.UniversalDefaults
import org.melopresto.jammer.uniffi.whobawiPaneLayoutJson
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import kotlin.math.hypot
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LessonRealRustMappingTest {
    @Test
    fun everyAvailableLessonViewContainsAllTargetsAndSmallPortraitRefusesIncompleteViews() {
        assumeTrue(
            "Route A host mapping needs -PmeloUniffiLibraryPath",
            System.getProperty("uniffi.component.melo_uniffi.libraryOverride") != null,
        )
        val songs = songDir().listFiles { file -> file.extension == "melosong" }!!
            .sortedBy { it.name }
            .map { LessonSongParser.parse(it.readText(), it.name) }
        val events = songs.flatMap { song -> song.notes.map { note -> song.title to note } }
        assertEquals(81, events.size)

        var availableEvents = 0
        var unavailableEvents = 0
        for (fixture in hosmFixtures()) {
            for (song in songs) {
                val anchor = lessonViewAnchor(fixture.width.toDouble(), fixture.height.toDouble(), fixture.pxPerMm,
                                              UniversalDefaults.fingertipWidthMm, false, song.notes)
                // At calibrated physical button size, this four-inch portrait
                // pane cannot show all seven targets. The app must hold the
                // lesson and request rotation, not start with missing buttons.
                val cannotFit = fixture.name == "floor-480x854" && song.title != "Mary Had a Little Lamb"
                assertEquals(cannotFit, anchor == null, "${fixture.name}: ${song.title}")
                if (anchor == null) {
                    unavailableEvents += song.notes.size
                    println("LESSON_VIEW unavailable fixture=${fixture.name} song=${song.title}")
                    continue
                }
                val cells = fixture.cells(anchor)
                for (note in song.notes) {
                    availableEvents++
                    val matches = cells.filter { it.label == note.targetLabel && it.note2032 != null }
                    assertEquals(1, matches.size, "${fixture.name} ${song.title}: ${note.targetLabel}")
                }
                println("MAPPING_RECEIPT fixture=${fixture.name} song=${song.title} checks=${song.notes.size} anchor=$anchor")
            }
        }
        assertEquals(269, availableEvents)
        assertEquals(55, unavailableEvents)
        assertEquals(324, availableEvents + unavailableEvents)
    }

    private fun HosmFixture.cells(anchor: org.melopresto.jammer.ViewAnchor): List<MappedCell> {
        val layout = whobawiPaneLayoutJson(
            width = width.toDouble(),
            height = height.toDouble(),
            pxPerMm = pxPerMm,
            fingerWidthMm = UniversalDefaults.fingertipWidthMm,
            mirrored = false,
            anchorNGen = anchor.nGen,
            anchorOctave = anchor.octave,
        )
        val cells = JSONObject(layout).getJSONArray("cells")
        return cells.toMappedCells()
    }

    private fun JSONArray.toMappedCells(): List<MappedCell> {
        val mapped = ArrayList<MappedCell>(length())
        for (index in 0 until length()) {
            val latticePoint = getJSONObject(index).getJSONObject("lattice_point")
            val nPer = latticePoint.getInt("nPer")
            val nGen = latticePoint.getInt("nGen")
            mapped += MappedCell(
                label = noteNameDisplayLabel(nPer, nGen, "melo-canonical-solfa"),
                note2032 = dtf0NoteForPeriodGenerator(nPer, nGen)?.toInt(),
            )
        }
        return mapped
    }

    private fun hosmFixtures(): List<HosmFixture> =
        listOf(
            HosmFixture("floor-480x854", 480, 854, 4.0),
            HosmFixture("floor-854x480", 854, 480, 4.0),
            HosmFixture("tier-720x1440", 720, 1440, 5.45),
            HosmFixture("tier-1440x720", 1440, 720, 5.45),
        )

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
}

private data class HosmFixture(
    val name: String,
    val width: Int,
    val height: Int,
    val diagonalInches: Double,
) {
    val pxPerMm: Double = hypot(width.toDouble(), height.toDouble()) / diagonalInches / 25.4
}

private data class MappedCell(
    val label: String,
    val note2032: Int?,
)
