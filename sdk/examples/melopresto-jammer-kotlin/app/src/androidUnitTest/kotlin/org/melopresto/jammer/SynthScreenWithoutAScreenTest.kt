// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/**
 * What the "Synthesizer screen" page says for a synthesizer that states no
 * screen of its own, which MeloPresto Synth is. The page's choice of words is
 * a `when` inside a composable (`SynthScreenPanel` in SynthScreen.kt), which a
 * unit test cannot call; so this holds the two things that make up what the
 * jammist reads: the branch that page takes for such a synthesizer, read from
 * its source, and the name and status the chooser gives it for MeloPresto
 * Synth.
 */
class SynthScreenWithoutAScreenTest {
    private val source = File("src/androidMain/kotlin/org/melopresto/jammer/SynthScreen.kt").readText()

    /** The body of `SynthScreenPanel`: from its heading to the next top-level declaration. */
    private val panel = source.substringAfter("private fun SynthScreenPanel(").substringBefore("\n}\n")

    @Test
    fun aSynthesizerWithNoScreenOfItsOwnIsNamedWithItsStatus() {
        assertTrue(
            panel.contains(
                """
            !outputs.chosenSynthHasScreen ->
                PageMessage("${'$'}{synth.chosenName} has no screen of its own. ${'$'}{synth.status}")
                """.trimIndent().prependIndent("            "),
            ),
            "the page no longer names the chosen synthesizer and its status when it has no screen of its own",
        )
        // No branch comes before it but the one for a device that can show no synthesizer's screen.
        val branches = Regex("""^\s{12}(\S.*?) ->""", RegexOption.MULTILINE).findAll(panel).map { it.groupValues[1] }.toList()
        assertEquals(listOf("!AapSynthScreen.deviceCanShowScreens()", "!outputs.chosenSynthHasScreen", "address == null", "else"), branches)
    }

    @Test
    fun thePageNamesNoSynthesizerInsideTheApp() {
        assertFalse(source.contains("BuiltIn"), "SynthScreen.kt still names a synthesizer inside the app")
        assertFalse(source.contains("Built-in"), "SynthScreen.kt still shows the words Built-in")
    }

    /** MeloPresto Singer (the synthesizer with none stored) and MeloPresto Synth (chosen by the jammist): neither has a screen of its own. */
    @Test
    fun meloPrestoSingerAndMeloPrestoSynthEachReadAsHavingNoScreenOfTheirOwn() {
        for ((name, urn, profile, chooseIt) in listOf(
            Triple("MeloPresto Singer", "urn:org.melopresto/singer", "melopresto-singer-in-jammer-0-1").let { listOf(it.first, it.second, it.third, "no") },
            listOf("MeloPresto Synth", "urn:org.melopresto/synth", "melopresto-synth-in-jammer-0-1", "yes"),
        )) {
            val engine = HostedSynthEngineFake().apply {
                openReply =
                    """{"mode":"MeloPrestoSupport","route":"melopresto_support","profile":"$profile","reason":"MeloPresto Support is confirmed","setup":[],"after_note_on_step":[2097153]}"""
            }
            val synth = HostedSynthPlugin(BuildConfig.APPLICATION_ID, urn, name, "0.1.0", 1, true)
            var opened: ((Result<HostedSynthInstance>) -> Unit)? = null
            val connector = object : HostedSynthConnector {
                override fun plugins() = listOf(synth)
                override fun open(plugin: HostedSynthPlugin, presetIndex: Int, result: (Result<HostedSynthInstance>) -> Unit) { opened = result }
                override fun audioSink(): HostedAudioSink = HostedAudioSinkFake()
            }
            val values = mutableMapOf<String, String>()
            val store = OutputChoiceStore(object : OutputChoiceKeyValue {
                override fun read(): Map<String, String> = values.toMap()
                override fun replace(values_: Map<String, String>) { values.clear(); values.putAll(values_) }
            })
            val chooser = JammerSynthChooser(engine, connector, store, { "[]" }, {}, { _, _ -> }).apply { refresh() }
            if (chooseIt == "yes") chooser.choose(synth.identity) else chooser.resume()
            opened!!(Result.success(HostedSynthInstanceFake()))
            val state = chooser.state
            // The words the page then shows, by the branch held above.
            assertEquals(
                "$name has no screen of its own. $name plays. It is sent each note's lattice position, the tuning and " +
                    "the motion values (MeloPresto Support) (profile $profile).",
                "${state.chosenName} has no screen of its own. ${state.status}",
            )
        }
    }
}
