// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.media.AudioManager
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

private class KeyValueFake(val values: MutableMap<String, String> = mutableMapOf()) : OutputChoiceKeyValue {
    override fun read(): Map<String, String> = values.toMap()
    override fun replace(values: Map<String, String>) {
        this.values.clear()
        this.values.putAll(values)
    }
}

/** Discovery and binding, faked: a test completes each bind when it chooses to. */
private class HostedSynthConnectorFake : HostedSynthConnector {
    var installed = listOf(MeloPrestoSingerPlugin, DexedPlugin, OdinPlugin)
    /** Why the host library could not be loaded, when it could not. */
    var unavailableReason: String? = null
    val pending = mutableListOf<Triple<HostedSynthPlugin, Int, (Result<HostedSynthInstance>) -> Unit>>()
    val sinks = mutableListOf<HostedAudioSinkFake>()
    override fun plugins(): List<HostedSynthPlugin> = installed
    /** When set, every start fails at once with this reason, before `open` returns. */
    var failEveryOpen: String? = null
    override fun open(plugin: HostedSynthPlugin, presetIndex: Int, result: (Result<HostedSynthInstance>) -> Unit) {
        pending += Triple(plugin, presetIndex, result)
        failEveryOpen?.let { result(Result.failure(IllegalStateException(it))) }
    }
    override fun audioSink(): HostedAudioSink = HostedAudioSinkFake().also { sinks += it }
    override fun unavailable(): String? = unavailableReason
    fun complete(index: Int, instance: HostedSynthInstanceFake = HostedSynthInstanceFake()): HostedSynthInstanceFake {
        pending[index].third(Result.success(instance))
        return instance
    }
    fun fail(index: Int, reason: String) = pending[index].third(Result.failure(IllegalStateException(reason)))
}

/** MeloPresto Singer as discovery lists it: the plug-in inside MeloPresto Jammer's own package. */
private val MeloPrestoSingerPlugin = HostedSynthPlugin(BuildConfig.APPLICATION_ID, "urn:org.melopresto/singer", "MeloPresto Singer", "0.1.0", 1, true)

/** MeloPresto Synth: the other plug-in of MeloPresto Jammer's own package, in the same process. */
private val MeloPrestoSynthPlugin = HostedSynthPlugin(BuildConfig.APPLICATION_ID, "urn:org.melopresto/synth", "MeloPresto Synth", "0.1.0", 1, true)

private val OdinPlugin = HostedSynthPlugin("org.androidaudioplugin.ports.juce.odin2", "juceaap:4f44494e", "Odin2 AAP", "1.0.0", 90, true)

private const val KeyNumbersReply =
    """{"mode":"KeyNumbers","route":"key_number_only","profile":"odin2-aap-0-9","reason":"MIDI 1 is confirmed; no richer tuning facility is confirmed","setup":[],"after_note_on_step":[2097153]}"""

private const val MeloPrestoSupportReply =
    """{"mode":"MeloPrestoSupport","route":"melopresto_support","profile":"melopresto-singer-in-jammer-0-1","reason":"MeloPresto Support is confirmed","setup":[],"after_note_on_step":[2097153]}"""

private const val MeloPrestoSingerId = "aap:${BuildConfig.APPLICATION_ID}/urn:org.melopresto/singer"
private const val MeloPrestoSynthId = "aap:${BuildConfig.APPLICATION_ID}/urn:org.melopresto/synth"

private const val StillPlays = "The button-field still plays, in silence: every note is recorded and sent to a chosen MIDI destination."

class SynthChooserTest {
    private val engine = HostedSynthEngineFake()
    private val connector = HostedSynthConnectorFake()
    private val keyValue = KeyValueFake()
    private var allOffs = 0
    private var started = 0
    /** The generation of each start the chooser asked for: the caller's clock calls [JammerSynthChooser.startDeadlinePassed] with it. */
    private val deadlines = mutableListOf<Int>()
    /** The tests' monotonic clock, in milliseconds: it stands still unless a test moves it. */
    private var now = 1_000_000L

    private fun chooser() = JammerSynthChooser(
        engine = engine,
        connector = connector,
        store = OutputChoiceStore(keyValue),
        profilesJson = { "[profiles]" },
        allOff = { allOffs += 1 },
        startOutput = { _, _ -> started += 1 },
        startBegan = { deadlines += it },
        // An abandoned instance is closed at once, on the test's thread, so that a test can look at it; one test below uses the real thread.
        inBackground = { work -> work() },
        nowMs = { now },
    ).apply { refresh() }

    /** A chooser with MeloPresto Singer playing, as after a first start of the app: `pending[0]` is its opening. */
    private fun playingMeloPrestoSinger(): JammerSynthChooser {
        engine.openReply = MeloPrestoSupportReply
        return chooser().apply {
            resume()
            connector.complete(0)
        }
    }

    @Test
    fun sleepingInstalledSynthsRemainVisibleAndIdentifyTheNeededAction() {
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        val option = chooser().state.options.single { it.identity == DexedPlugin.identity }
        assertTrue(option.label.contains("Sleeping"))
        assertTrue(option.label.contains("setup needed"))
    }

    @Test
    fun choosingASleepingSynthKeepsThePlayingChoiceAndRequestsSetupWithoutBindingIt() {
        val chooser = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        chooser.refresh()
        val starts = connector.pending.size
        chooser.choose(DexedPlugin.identity)
        assertEquals(starts, connector.pending.size)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals(DexedPlugin.identity, chooser.state.setup?.identity)
        assertEquals(MeloPrestoSingerId, OutputChoiceStore(keyValue).synth().identity)
    }

    @Test
    fun returningAfterEnablingTheRequestedSynthRefreshesAndStartsOnlyThatSynth() {
        val chooser = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        chooser.refresh()
        chooser.choose(DexedPlugin.identity)
        chooser.suspend()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin)
        chooser.resume()
        assertEquals(DexedPlugin.identity, chooser.state.chosen)
        assertNull(chooser.state.setup)
        assertEquals(DexedPlugin.identity, connector.pending.last().first.identity)
        assertEquals(2, connector.pending.size, "only Singer and the requested enabled synth were started")
    }

    @Test
    fun cancellingSleepingSynthSetupKeepsItsChoiceEvenIfTheSynthIsLaterEnabled() {
        val chooser = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        chooser.choose(DexedPlugin.identity)
        chooser.dismissSetup()
        chooser.suspend()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin)
        chooser.resume()
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertNull(chooser.state.setup)
        assertTrue(connector.pending.all { it.first.identity == MeloPrestoSingerId })
    }

    @Test
    fun returningWithoutEnablingKeepsSetupVisibleAndDoesNotTryBindingTheDisabledSynth() {
        val chooser = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Disabled))
        chooser.choose(DexedPlugin.identity)
        chooser.suspend()
        chooser.resume()
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals(DexedPlugin.identity, chooser.state.setup?.identity)
        assertTrue(connector.pending.all { it.first.identity == MeloPrestoSingerId })
    }

    @Test
    fun aStoredSynthPutToSleepWhileAwayGetsSetupAndDoesNotBindUntilEnabled() {
        val chooser = playingMeloPrestoSinger()
        chooser.choose(DexedPlugin.identity)
        connector.complete(1)
        chooser.suspend()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        chooser.resume()
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals(DexedPlugin.identity, chooser.state.setup?.identity)
        assertEquals(1, connector.pending.count { it.first.identity == DexedPlugin.identity })
    }

    @Test
    fun aNewSleepingStateIsCheckedEvenIfTheMenuHadListedTheSynthAsReady() {
        val chooser = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        chooser.choose(DexedPlugin.identity)
        assertEquals(DexedPlugin.identity, chooser.state.setup?.identity)
        assertEquals(1, connector.pending.size)
    }

    @Test
    fun theRequestedSynthSurvivesJammerBeingRecreatedWhileSettingsIsOpen() {
        val old = playingMeloPrestoSinger()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin.copy(availability = SynthAvailability.Sleeping))
        old.choose(DexedPlugin.identity)
        old.suspend()
        connector.installed = listOf(MeloPrestoSingerPlugin, DexedPlugin)
        val recreated = chooser()
        recreated.resume()
        assertEquals(DexedPlugin.identity, recreated.state.chosen)
        assertNull(recreated.state.setup)
        assertNull(OutputChoiceStore(keyValue).pendingSynthSetup())
    }

    @Test
    fun theListIsMeloPrestoSingerAndThenEachOtherInstalledSynthesizerAsDiscoveryGivesThem() {
        connector.installed = listOf(DexedPlugin, MeloPrestoSingerPlugin, OdinPlugin)
        val state = chooser().state
        assertEquals(
            listOf(
                SynthOption(MeloPrestoSingerId, "MeloPresto Singer, version 0.1.0 (1)"),
                SynthOption("aap:org.androidaudioplugin.ports.juce.dexed/juceaap:44657864", "Dexed AAP, version 1.0.0 (130)"),
                SynthOption("aap:org.androidaudioplugin.ports.juce.odin2/juceaap:4f44494e", "Odin2 AAP, version 1.0.0 (90)"),
            ),
            state.options,
        )
        assertEquals(MeloPrestoSingerId, state.chosen, "MeloPresto Singer is the choice until the jammist makes another")
        assertEquals("MeloPresto Singer", state.chosenName)
        assertNull(state.notice)
        assertFalse(state.canRetry)
        assertFalse(state.options.any { it.label.contains("Built", ignoreCase = true) })
    }

    @Test
    fun meloPrestoSingersIdentityIsThePlugInsOwnAndItsProfiles() {
        assertEquals(MeloPrestoSingerId, OutputChoiceStore.MeloPrestoSingerIdentity)
        assertEquals(MeloPrestoSingerPlugin.identity, OutputChoiceStore.MeloPrestoSingerIdentity)
        assertEquals(StoredSynth(MeloPrestoSingerId, "MeloPresto Singer", -1), OutputChoiceStore.SynthWithNoneStored)
        assertEquals(MeloPrestoSynthId, OutputChoiceStore.MeloPrestoSynthIdentity)
        assertEquals(MeloPrestoSynthPlugin.identity, OutputChoiceStore.MeloPrestoSynthIdentity)
        assertEquals(listOf(MeloPrestoSingerId, MeloPrestoSynthId), OutputChoiceStore.OwnSynthIdentities, "MeloPresto Singer first")
        // The receiver profile measured on each plug-in matches it by the same package and plug-in identifier.
        for ((plugin, name) in listOf(MeloPrestoSingerPlugin to "melopresto-singer-in-jammer-0-1", MeloPrestoSynthPlugin to "melopresto-synth-in-jammer-0-1")) {
            val profile = org.json.JSONObject(java.io.File("../../../realtime-export/profiles/$name.json").readText())
            assertEquals("${plugin.measuredPackageName}/${plugin.pluginId}", profile.getJSONObject("endpoint_match").getString("stable_id_prefix"), name)
            val thirdParty = plugin.copy(packageName = "com.example.instrument")
            assertEquals(thirdParty.packageName, thirdParty.measuredPackageName)
        }
    }

    @Test
    fun theMenuListsMeloPrestoSingerThenMeloPrestoSynthThenTheOthers() {
        connector.installed = listOf(DexedPlugin, MeloPrestoSynthPlugin, OdinPlugin, MeloPrestoSingerPlugin)
        val state = chooser().state
        assertEquals(
            listOf("MeloPresto Singer, version 0.1.0 (1)", "MeloPresto Synth, version 0.1.0 (1)", "Dexed AAP, version 1.0.0 (130)", "Odin2 AAP, version 1.0.0 (90)"),
            state.options.map { it.label },
        )
        assertEquals(MeloPrestoSingerId, state.chosen, "with none stored the synthesizer is MeloPresto Singer")
        assertFalse(state.options.any { it.label.contains("Built", ignoreCase = true) })
        // MeloPresto Synth is listed only when it is installed; MeloPresto Singer always, because it is the choice.
        connector.installed = listOf(DexedPlugin)
        assertEquals(listOf("MeloPresto Singer", "Dexed AAP, version 1.0.0 (130)"), chooser().state.options.map { it.label })
    }

    @Test
    fun meloPrestoSynthChosenByTheJammistIsGivenOneStartByItselfAndThenRetryAndNeverGivesWayToMeloPrestoSinger() {
        connector.installed = listOf(MeloPrestoSingerPlugin, MeloPrestoSynthPlugin, DexedPlugin)
        val chooser = chooser()
        chooser.choose(MeloPrestoSynthId)
        assertEquals(MeloPrestoSynthId, OutputChoiceStore(keyValue).synth().identity)
        connector.complete(0)
        assertTrue(chooser.state.status.startsWith("MeloPresto Synth plays."))
        // Its process stops (the one process both plug-ins of the package run in): one start by itself.
        chooser.ended(chooser.generation)
        assertEquals(listOf(MeloPrestoSynthPlugin, MeloPrestoSynthPlugin), connector.pending.map { it.first })
        assertEquals("MeloPresto Synth stopped. MeloPresto Jammer is starting it again; notes are silent until it is ready.", chooser.state.notice)
        connector.fail(1, "its process could not be started")
        assertEquals(2, connector.pending.size, "no further start, and MeloPresto Singer is not started in its place: it runs in the same process")
        assertEquals(MeloPrestoSynthId, chooser.state.chosen, "the choice stands")
        assertEquals(
            "MeloPresto Synth stopped. No synthesizer can sound: MeloPresto Synth could not be started (its process could not be started). $StillPlays Tap Retry to start MeloPresto Synth again.",
            chooser.state.notice,
        )
        assertTrue(chooser.state.canRetry)
        chooser.retry()
        assertEquals(MeloPrestoSynthPlugin, connector.pending[2].first)
        connector.complete(2)
        assertTrue(chooser.state.status.startsWith("MeloPresto Synth plays."))
        assertNull(chooser.state.notice)
    }

    @Test
    fun meloPrestoSingerThatCannotStartDoesNotGiveWayToMeloPrestoSynth() {
        connector.installed = listOf(MeloPrestoSingerPlugin, MeloPrestoSynthPlugin, DexedPlugin)
        connector.failEveryOpen = "its process stops as it starts"
        val chooser = chooser()
        chooser.resume()
        assertEquals(listOf(MeloPrestoSingerPlugin, MeloPrestoSingerPlugin), connector.pending.map { it.first }, "the start and one start by itself, and no other synthesizer")
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertTrue(chooser.state.canRetry)
        // A third-party synthesizer that cannot start gives way to MeloPresto Singer, not to MeloPresto Synth.
        chooser.choose(DexedPlugin.identity)
        assertEquals(listOf(DexedPlugin, MeloPrestoSingerPlugin, MeloPrestoSingerPlugin), connector.pending.drop(2).map { it.first })
        assertTrue(chooser.state.notice!!.startsWith("Dexed AAP could not be started (its process stops as it starts). No synthesizer can sound: MeloPresto Singer could not be started"))
    }

    @Test
    fun twoPlugInsOfOneNameAndVersionAreToldApartByTheirPackage() {
        // MeloPresto Singer inside MeloPresto Jammer, and the same name and version from another package
        // (a device that still holds the retired separate app): each label names its package.
        val other = HostedSynthPlugin("org.melopresto.synth.aap", "urn:org.melopresto/synth", "MeloPresto Singer", "0.1.0", 1, true)
        connector.installed = listOf(DexedPlugin, MeloPrestoSingerPlugin, other)
        val labels = chooser().state.options.map { it.label }
        assertEquals(
            listOf(
                "MeloPresto Singer, version 0.1.0 (1), from ${BuildConfig.APPLICATION_ID}",
                "Dexed AAP, version 1.0.0 (130)",
                "MeloPresto Singer, version 0.1.0 (1), from org.melopresto.synth.aap",
            ),
            labels,
        )
    }

    @Test
    fun withNothingStoredMeloPrestoSingerIsStartedAndPlaysAndNotesAreSilentUntilItIsReady() {
        engine.openReply = MeloPrestoSupportReply
        val chooser = chooser()
        assertEquals("No synthesizer plays. Notes are silent; each is still recorded and sent to a chosen MIDI destination.", chooser.state.status, "before the app is in the foreground")
        chooser.resume()
        assertEquals(MeloPrestoSingerPlugin, connector.pending.single().first, "the synthesizer started is MeloPresto Singer")
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        assertNull(engine.opened, "nothing sounds until the plug-in is bound")
        connector.complete(0)
        assertEquals(MeloPrestoSingerPlugin to "[profiles]", engine.opened)
        assertEquals(1, started, "its audio starts")
        assertEquals(
            "MeloPresto Singer plays. It is sent each note's lattice position, the tuning and the motion values (MeloPresto Support) (profile melopresto-singer-in-jammer-0-1).",
            chooser.state.status,
        )
        assertNull(chooser.state.notice)
        assertFalse(chooser.state.canRetry)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
    }

    @Test
    fun aChosenSynthesizerPlaysOnceItIsReadyAndNotesAreSilentUntilThen() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        assertEquals(DexedPlugin.identity, chooser.state.chosen)
        assertEquals("Starting Dexed AAP. Notes are silent until it is ready.", chooser.state.status)
        assertNull(engine.opened, "nothing is opened in the engine until the plug-in is bound")
        val instance = connector.complete(0)
        assertEquals(DexedPlugin to "[profiles]", engine.opened)
        assertEquals(1, started, "its audio starts")
        assertEquals(
            "Dexed AAP plays. Each note is sent its own pitch, as this build was measured to follow (profile dexed-aap-0-9).",
            chooser.state.status,
        )
        assertEquals(listOf("INIT", "BRASS 1"), chooser.state.presetNames)
        assertFalse(instance.closed)
    }

    @Test
    fun presetListClearsDuringSelectionAndRestoresTheChosenNameOnlyAfterOpening() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        assertTrue(chooser.state.presetsLoading)
        assertTrue(chooser.state.presetNames.isEmpty())
        val first = connector.complete(0)
        assertFalse(chooser.state.presetsLoading)
        assertEquals(-1, chooser.state.presetIndex, "keep the synthesizer's initial sound")
        assertEquals(listOf("INIT", "BRASS 1"), chooser.state.presetNames)

        chooser.choose(DexedPlugin.identity, presetIndex = 1)
        assertTrue(first.closed, "release the old instance before opening the preset")
        assertTrue(chooser.state.presetsLoading)
        assertTrue(chooser.state.presetNames.isEmpty(), "old menu entries must not remain selectable")
        assertEquals(1, connector.pending.last().second)
        connector.complete(1)
        assertFalse(chooser.state.presetsLoading)
        assertEquals("BRASS 1", chooser.state.presetNames[chooser.state.presetIndex])

        chooser.suspend()
        chooser.resume()
        assertTrue(chooser.state.presetsLoading)
        assertEquals(1, connector.pending.last().second, "restore the chosen preset on return")
        connector.complete(2)
        assertEquals("BRASS 1", chooser.state.presetNames[chooser.state.presetIndex])

        chooser.choose(OdinPlugin.identity)
        assertTrue(chooser.state.presetsLoading)
        assertTrue(chooser.state.presetNames.isEmpty(), "switching synth clears the previous synth's names")
    }

    @Test
    fun aReadySynthWithNoPresetsIsNotReportedAsStillLoading() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val instance = object : HostedSynthInstance by HostedSynthInstanceFake() {
            override val presetNames = emptyList<String>()
        }
        connector.pending.single().third(Result.success(instance))
        assertFalse(chooser.state.presetsLoading)
        assertTrue(chooser.state.presetNames.isEmpty())
        assertFalse(chooser.state.canRetry, "an empty preset list is not a synth failure")
    }

    @Test
    fun aSynthesizerSentKeyNumbersAloneSaysSoInPlainWords() {
        engine.openReply = KeyNumbersReply
        val chooser = chooser()
        chooser.choose(OdinPlugin.identity)
        connector.complete(0)
        assertEquals(
            "Odin2 AAP plays. It is sent key numbers alone, because this build was measured to have no way to be sent each note's pitch " +
                "(profile odin2-aap-0-9). Every note sounds at the nearest key of 12-edo (the octave in 12 equal steps).",
            chooser.state.status,
        )
        engine.openReply = KeyNumbersReply.replace("\"odin2-aap-0-9\"", "null")
        chooser.choose(DexedPlugin.identity)
        connector.complete(1)
        assertEquals(
            "Dexed AAP plays. It is sent key numbers alone, because this build has not been measured. " +
                "Every note sounds at the nearest key of 12-edo (the octave in 12 equal steps).",
            chooser.state.status,
        )
    }

    @Test
    fun aNewChoiceMadeWhileThePreviousOneIsStillConnectingWins() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        chooser.choose(OdinPlugin.identity)
        // The first bind completes late: its instance is closed at once and never plays.
        val late = connector.complete(0)
        assertTrue(late.closed)
        assertNull(engine.opened)
        assertEquals(0, started)
        assertEquals("Starting Odin2 AAP. Notes are silent until it is ready.", chooser.state.status)
        val wanted = connector.complete(1)
        assertFalse(wanted.closed)
        assertEquals(OdinPlugin, engine.opened?.first)
        assertEquals(OdinPlugin.identity, chooser.state.chosen)
    }

    @Test
    fun everyChangeOfSynthesizerFirstEndsEveryNoteSoThatAHeldTouchSoundsNothingInTheNewOne() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        assertEquals(1, allOffs, "when the choice is made")
        connector.complete(0)
        assertEquals(2, allOffs, "and again at the moment the new synthesizer takes over")
        chooser.choose(MeloPrestoSingerId)
        assertEquals(3, allOffs)
        assertEquals(listOf("open", "release", "close"), engine.calls.toList(), "the old synthesizer's held notes are released, then it is closed")
        assertEquals(MeloPrestoSingerPlugin, connector.pending[1].first, "and the new choice is started")
    }

    @Test
    fun aThirdPartySynthesizerRemovedWhileChosenGivesWayToMeloPrestoSingerAndSaysSo() {
        engine.openReply = MeloPrestoSupportReply
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val instance = connector.complete(0)
        connector.installed = listOf(MeloPrestoSingerPlugin, OdinPlugin)
        chooser.refresh()
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        assertTrue(instance.closed)
        assertTrue(engine.closed)
        assertEquals(listOf(MeloPrestoSingerId, "aap:org.androidaudioplugin.ports.juce.odin2/juceaap:4f44494e"), chooser.state.options.map { it.identity })
        assertEquals(MeloPrestoSingerId, OutputChoiceStore(keyValue).synth().identity, "the stored choice is MeloPresto Singer, never another third-party synthesizer")
        assertEquals(MeloPrestoSingerPlugin, connector.pending[1].first, "MeloPresto Singer is started in its place")
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        connector.complete(1)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice, "the notice stays until the next choice")
        assertFalse(chooser.state.canRetry)
    }

    @Test
    fun heldNotesEndedBecauseTheSynthesizerFellBehindAreSaidOncePerOccurrence() {
        var ended = 0L
        val chooser = JammerSynthChooser(
            engine = engine,
            connector = connector,
            store = OutputChoiceStore(keyValue),
            profilesJson = { "[profiles]" },
            allOff = { allOffs += 1 },
            startOutput = { _, _ -> started += 1 },
            heldNotesEnded = { ended },
        ).apply { refresh() }
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        assertFalse(chooser.lookForEndedNotes(), "nothing has happened")
        assertNull(chooser.state.notice)
        ended = 1
        assertTrue(chooser.lookForEndedNotes())
        assertEquals(
            "Dexed AAP fell behind, so MeloPresto Jammer ended the notes it was holding. Play them again.",
            chooser.state.notice,
        )
        assertFalse(chooser.lookForEndedNotes(), "said once")
        ended = 2
        assertTrue(chooser.lookForEndedNotes(), "said again for the next time it happens")
    }

    @Test
    fun aThirdPartySynthesizerWhoseAppStopsWhileItPlaysGivesWayToMeloPrestoSingerAndSaysSo() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val instance = connector.complete(0)
        chooser.ended(chooser.generation)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        assertTrue(instance.closed)
        assertTrue(engine.closed)
        assertEquals(MeloPrestoSingerPlugin, connector.pending[1].first)
        assertNull(chooser.apply { choose(OdinPlugin.identity) }.state.notice, "a new choice clears the notice")
    }

    @Test
    fun aChangeOfSynthesizerClosesTheSynthesizerScreenBeforeTheInstance() {
        // The order JammerOutputs relies on: the chooser closes the screen first, in the one place it closes an instance.
        val log = mutableListOf<String>()
        val chooser = JammerSynthChooser(
            engine = engine,
            connector = connector,
            store = OutputChoiceStore(keyValue),
            profilesJson = { "[profiles]" },
            allOff = { allOffs += 1 },
            startOutput = { _, _ -> started += 1 },
            instanceClosing = { log += "screen-close" },
        ).apply { refresh() }
        chooser.choose(DexedPlugin.identity)
        log.clear()
        connector.complete(0, HostedSynthInstanceFake(log))
        chooser.ended(chooser.generation)
        assertEquals(listOf("screen-close", "instance-close"), log.filter { it == "screen-close" || it == "instance-close" })
        // A new choice and the background close the screen first as well (pending[1] is MeloPresto Singer, started when Dexed stopped).
        log.clear()
        chooser.choose(OdinPlugin.identity)
        connector.complete(2, HostedSynthInstanceFake(log))
        log.clear()
        chooser.suspend()
        assertEquals(listOf("screen-close", "instance-close"), log.filter { it == "screen-close" || it == "instance-close" })
        // The reopen at a new output rate closes the screen before the instance it belongs to.
        chooser.resume()
        connector.complete(3, HostedSynthInstanceFake(log))
        log.clear()
        chooser.rateChanged(chooser.generation)
        assertEquals(listOf("screen-close", "instance-close"), log.filter { it == "screen-close" || it == "instance-close" })
    }

    @Test
    fun aStreamOpenedAgainAtAnotherRateOpensTheSameSynthesizerAgainAndNotesAreSilentUntilItIsReady() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val first = connector.complete(0)
        val generation = chooser.generation
        chooser.rateChanged(generation - 1)
        assertFalse(first.closed, "a late notice of an earlier generation changes nothing")
        chooser.rateChanged(generation)
        assertTrue(first.closed, "the instance opened at the old rate is closed")
        assertEquals(DexedPlugin.identity, chooser.state.chosen, "the choice stands")
        assertNull(chooser.state.notice)
        assertEquals(listOf("open", "release", "close"), engine.calls.toList(), "the old opening's notes are released and it is closed; the engine is silent meanwhile")
        assertEquals("Opening Dexed AAP again at the output's new rate. Notes are silent until it is ready.", chooser.state.status)
        assertEquals(2, connector.pending.size, "and the same synthesizer is opened again, at the stream's rate")
        assertEquals(DexedPlugin, connector.pending[1].first)
        chooser.reopenTakingLong(chooser.generation)
        assertEquals("Dexed AAP is being opened again at the output's new rate; notes are silent until it is ready.", chooser.state.notice, "said on the screen when it takes long")
        connector.complete(1)
        assertEquals(2, started)
        assertNull(chooser.state.notice, "and no longer once it plays")
    }

    @Test
    fun aReopenThatFindsTheSynthesizerGoneGivesWayToMeloPrestoSinger() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        // Dexed's app is removed, and the stream's rate changes before Android's notice of the removal arrives.
        connector.installed = listOf(MeloPrestoSingerPlugin, OdinPlugin)
        chooser.rateChanged(chooser.generation)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status, "not the words of a reopen")
    }

    @Test
    fun aSoundOutputNotYetReadyKeepsTheChoiceAndStartsTheSynthesizerWhenItIs() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.pending[0].third(Result.failure(HostedStreamNotReady()))
        assertEquals(DexedPlugin.identity, chooser.state.chosen, "the choice stands")
        assertEquals(DexedPlugin.identity, OutputChoiceStore(keyValue).synth().identity, "and stays stored")
        assertEquals("The sound output is not ready yet. Dexed AAP will start when it is.", chooser.state.notice)
        assertEquals("The sound output has not started. Dexed AAP starts when it does; notes are silent until then.", chooser.state.status)
        assertTrue(chooser.waitingForStream)
        assertFalse(chooser.state.canRetry, "it starts by itself when the output does")
        chooser.streamReady()
        assertEquals(2, connector.pending.size, "it is started again once the stream runs")
        connector.complete(1)
        assertEquals(1, started)
        assertNull(chooser.state.notice)
        assertFalse(chooser.waitingForStream)
    }

    @Test
    fun aReopenOfAThirdPartySynthesizerThatFailsGivesWayToMeloPrestoSinger() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.rateChanged(chooser.generation)
        connector.fail(1, "the plug-in app does not answer")
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP could not be started (the plug-in app does not answer). MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
    }

    @Test
    fun aLateNoticeFromASynthesizerThatIsNoLongerTheChoiceChangesNothing() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        val dexedGeneration = chooser.generation
        chooser.choose(OdinPlugin.identity)
        val odin = connector.complete(1)
        // Odin2 plays now. The notice that Dexed's app stopped arrives late, with Dexed's generation.
        chooser.ended(dexedGeneration)
        assertEquals(OdinPlugin.identity, chooser.state.chosen)
        assertNull(chooser.state.notice)
        assertFalse(odin.closed, "the synthesizer that plays is not closed for another one's ending")
        assertTrue(chooser.state.status.startsWith("Odin2 AAP plays."))
    }

    @Test
    fun aThirdPartySynthesizerWhoseSetupFailsGivesWayToMeloPrestoSingerAndLeavesNothingOpen() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        // A failure that is not a RuntimeException, while the setup is handed over.
        engine.openReply = """{"mode":"Mpe","route":"mpe","profile":"p","reason":"r","after_note_on_step":[],"setup":[{"words":[1],"after_note_on":false}]}"""
        val instance = HostedSynthInstanceFake().apply { addUmpFailure = java.io.IOException("the plug-in app has gone") }
        connector.complete(0, instance)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP could not be started (the plug-in app has gone). MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        assertTrue(instance.closed && engine.closed && connector.sinks.single().closed)
        assertEquals(0, started)
    }

    @Test
    fun aThirdPartySynthesizerThatCannotBeStartedGivesWayToMeloPrestoSingerWithTheReason() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.fail(0, "no connection after 30 seconds")
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals(
            "Dexed AAP could not be started (no connection after 30 seconds). MeloPresto Jammer went to MeloPresto Singer.",
            chooser.state.notice,
        )
        // The shared selection may refuse a plug-in; the reason it gives is shown.
        engine.refusal = "this plug-in states no input port that takes UMP"
        chooser.choose(OdinPlugin.identity)
        val instance = connector.complete(2)
        assertTrue(instance.closed)
        assertEquals(
            "Odin2 AAP could not be started (this plug-in states no input port that takes UMP). MeloPresto Jammer went to MeloPresto Singer.",
            chooser.state.notice,
        )
    }

    @Test
    fun whenMeloPrestoSingersProcessStopsItIsStartedAgainOnceAndTheNoticeSaysSo() {
        val chooser = playingMeloPrestoSinger()
        chooser.ended(chooser.generation)
        assertEquals("MeloPresto Singer stopped. MeloPresto Jammer is starting it again; notes are silent until it is ready.", chooser.state.notice)
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        assertEquals(2, connector.pending.size, "started again by itself, once")
        assertFalse(chooser.state.canRetry)
        connector.complete(1)
        assertEquals("MeloPresto Singer stopped, and MeloPresto Jammer started it again.", chooser.state.notice)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))

        // It stops a second time: nothing more is started by itself.
        chooser.ended(chooser.generation)
        assertEquals(2, connector.pending.size, "no second start by itself")
        assertTrue(chooser.state.canRetry)
        assertEquals("No synthesizer can sound: MeloPresto Singer stopped again. $StillPlays Tap Retry to start MeloPresto Singer again.", chooser.state.notice)
        assertEquals("No synthesizer plays. Notes are silent; each is still recorded and sent to a chosen MIDI destination.", chooser.state.status)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen, "the choice stands")
        assertEquals(MeloPrestoSingerId, OutputChoiceStore(keyValue).synth().identity)
        assertTrue(engine.closed)

        // "Retry" starts it again, and allows one start by itself again.
        chooser.retry()
        assertEquals(3, connector.pending.size)
        assertNull(chooser.state.notice)
        assertFalse(chooser.state.canRetry)
        connector.complete(2)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        chooser.ended(chooser.generation)
        assertEquals(4, connector.pending.size, "one start by itself after the jammist's Retry")
    }

    @Test
    fun meloPrestoSingerThatCannotBeStartedIsStartedOnceMoreByItselfAndThenLeavesNoSynthesizerAndOffersRetry() {
        val chooser = chooser()
        chooser.resume()
        val before = allOffs
        // Its process stops while it is connecting, or it does not answer: the start fails.
        connector.fail(0, "the plug-in's process stopped")
        assertEquals(2, connector.pending.size, "one more start by itself")
        assertEquals(MeloPrestoSingerPlugin, connector.pending[1].first)
        assertFalse(chooser.state.canRetry, "it is being started")
        assertEquals(
            "MeloPresto Singer could not be started (the plug-in's process stopped). MeloPresto Jammer is starting it again; notes are silent until it is ready.",
            chooser.state.notice,
        )
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        connector.fail(1, "no connection after 30 seconds")
        assertEquals(2, connector.pending.size, "and no further start by itself")
        assertTrue(chooser.state.canRetry)
        assertEquals(
            "No synthesizer can sound: MeloPresto Singer could not be started, also at a second try (no connection after 30 seconds). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertTrue(allOffs > before, "every held note is ended")
        assertEquals(0, started)
        // Nothing that happens by itself starts it: a change of what is installed, a look for ended notes, the audio focus.
        chooser.refresh()
        chooser.lookForEndedNotes()
        chooser.audioFocus(held = false)
        chooser.audioFocus(held = true)
        assertEquals(2, connector.pending.size)
        assertTrue(chooser.state.canRetry)
        assertTrue(chooser.state.notice!!.startsWith("No synthesizer can sound: MeloPresto Singer could not be started"), "the notice stays")
        chooser.retry()
        assertEquals(3, connector.pending.size)
        connector.complete(2)
        assertEquals(1, started)
        assertFalse(chooser.state.canRetry)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aStartByItselfAfterAFailedStartThatSucceedsSaysSoAndIsTheOnlyOneUntilTheJammistActs() {
        engine.openReply = MeloPrestoSupportReply
        val chooser = chooser()
        chooser.resume()
        connector.fail(0, "the plug-in's process stopped")
        connector.complete(1)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertEquals("MeloPresto Singer could not be started at first (the plug-in's process stopped), and MeloPresto Jammer started it again.", chooser.state.notice)
        assertFalse(chooser.state.canRetry)
        // The one start by itself is spent: when its process then stops, nothing more is started by itself.
        chooser.ended(chooser.generation)
        assertEquals(2, connector.pending.size)
        assertTrue(chooser.state.canRetry)
        assertEquals("No synthesizer can sound: MeloPresto Singer stopped. $StillPlays Tap Retry to start MeloPresto Singer again.", chooser.state.notice)
    }

    @Test
    fun afterAStopAndAStartByItselfAFailedStartIsNotStartedAgain() {
        val chooser = playingMeloPrestoSinger()
        chooser.ended(chooser.generation)
        assertEquals(2, connector.pending.size, "the one start by itself")
        connector.fail(1, "the plug-in's process stopped")
        assertEquals(2, connector.pending.size, "it is spent: a start that fails now starts nothing")
        assertEquals(
            "MeloPresto Singer stopped. No synthesizer can sound: MeloPresto Singer could not be started (the plug-in's process stopped). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertTrue(chooser.state.canRetry)
    }

    @Test
    fun startsThatAlwaysFailAtOnceFormNoLoopOneStartByItselfForEachActOfTheJammist() {
        connector.failEveryOpen = "its process stops as it starts"
        val chooser = chooser()
        chooser.resume()
        assertEquals(listOf(MeloPrestoSingerPlugin, MeloPrestoSingerPlugin), connector.pending.map { it.first }, "the start and one start by itself")
        assertTrue(chooser.state.canRetry)
        chooser.retry()
        assertEquals(4, connector.pending.size, "Retry: a start and one start by itself")
        assertTrue(chooser.state.canRetry)
        // Nothing but an act of the jammist starts anything more.
        chooser.refresh()
        chooser.streamReady()
        chooser.audioFocus(held = false)
        chooser.audioFocus(held = true)
        chooser.ended(chooser.generation)
        chooser.rateChanged(chooser.generation)
        assertEquals(4, connector.pending.size)
        // A third-party choice that fails gives way to MeloPresto Singer, which is given its one start by itself.
        chooser.choose(DexedPlugin.identity)
        assertEquals(listOf(DexedPlugin, MeloPrestoSingerPlugin, MeloPrestoSingerPlugin), connector.pending.drop(4).map { it.first })
        assertTrue(chooser.state.canRetry)
        assertEquals(
            "Dexed AAP could not be started (its process stops as it starts). No synthesizer can sound: MeloPresto Singer could not be started, also at a second try (its process stops as it starts). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        // Leaving and returning is an act of the jammist too.
        chooser.suspend()
        chooser.resume()
        assertEquals(9, connector.pending.size)
    }

    @Test
    fun aDeviceThatCannotRunMeloPrestoSingerIsNotGivenAStartByItself() {
        connector.unavailableReason = "libandroidaudioplugin.so not found"
        val chooser = chooser()
        chooser.resume()
        connector.fail(0, "the AAP host library could not be loaded")
        assertEquals(1, connector.pending.size)
        assertTrue(chooser.state.canRetry)
    }

    @Test
    fun aDeviceThatCannotLoadTheHostLibraryLeavesNoSynthesizerAndSaysWhy() {
        connector.installed = emptyList()
        connector.unavailableReason = "libandroidaudioplugin.so not found"
        val chooser = chooser()
        chooser.resume()
        assertEquals(listOf(SynthOption(MeloPrestoSingerId, "MeloPresto Singer")), chooser.state.options, "MeloPresto Singer is still the choice shown")
        assertEquals(
            "No synthesizer can sound: this device cannot run MeloPresto Singer (libandroidaudioplugin.so not found). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertTrue(chooser.state.canRetry)
        assertTrue(connector.pending.isEmpty())
        chooser.retry()
        assertTrue(chooser.state.canRetry, "still none, and it says so again")
    }

    @Test
    fun meloPrestoSingerMissingFromThePackageLeavesNoSynthesizerAndSaysSo() {
        connector.installed = listOf(DexedPlugin)
        val chooser = chooser()
        chooser.resume()
        assertEquals(
            "No synthesizer can sound: MeloPresto Singer was not found in this copy of MeloPresto Jammer. $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertTrue(connector.pending.isEmpty(), "no other synthesizer is started in its place")
        assertEquals(MeloPrestoSingerId, chooser.state.options.first().identity)
    }

    @Test
    fun aSoundOutputThatCannotBeOpenedLeavesNoSynthesizerAndTheChoiceStands() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val instance = connector.complete(0)
        chooser.soundOutputFailed()
        assertTrue(instance.closed)
        assertEquals(DexedPlugin.identity, chooser.state.chosen, "the synthesizer did not fail: the choice stands")
        assertEquals(DexedPlugin.identity, OutputChoiceStore(keyValue).synth().identity)
        assertEquals("No synthesizer can sound: the sound output could not be opened. $StillPlays Tap Retry to start Dexed AAP again.", chooser.state.notice)
        assertTrue(chooser.state.canRetry)
        assertEquals(1, connector.pending.size)
        chooser.retry()
        assertEquals(DexedPlugin, connector.pending[1].first)
    }

    @Test
    fun aThirdPartySynthesizerThatStopsWhenMeloPrestoSingerCannotStartSaysBoth() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.ended(chooser.generation)
        connector.fail(1, "its process could not be started")
        assertEquals(
            "Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer. MeloPresto Singer could not be started (its process could not be started). MeloPresto Jammer is starting it again; notes are silent until it is ready.",
            chooser.state.notice,
            "MeloPresto Singer is given its one start by itself",
        )
        connector.fail(2, "its process could not be started")
        assertEquals(
            "Dexed AAP stopped. No synthesizer can sound: MeloPresto Singer could not be started, also at a second try (its process could not be started). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertTrue(chooser.state.canRetry)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
    }

    @Test
    fun noJammistVisibleWordingNamesASynthesizerInsideTheApp() {
        val notices = listOf(
            HostedSynthNotice.NoSynthesizerPlays,
            HostedSynthNotice.wentToMeloPrestoSinger(HostedSynthNotice.stopped("Dexed AAP")),
            HostedSynthNotice.noSynthesizer(HostedSynthNotice.NoSoundOutput, "MeloPresto Singer"),
            HostedSynthNotice.noSynthesizer(HostedSynthNotice.notInThisCopy("MeloPresto Singer"), "MeloPresto Singer"),
            HostedSynthNotice.noSynthesizer(HostedSynthNotice.deviceCannotRunIt("MeloPresto Synth", "the host library could not be loaded"), "MeloPresto Synth"),
            HostedSynthNotice.startingAgain(HostedSynthNotice.stopped("MeloPresto Singer")),
            HostedSynthNotice.startingAgain(HostedSynthNotice.couldNotStart("MeloPresto Singer", IllegalStateException("its process stopped"))),
            HostedSynthNotice.startedAgain("MeloPresto Singer"),
            HostedSynthNotice.startedAfterAFailedStart("MeloPresto Singer", IllegalStateException("its process stopped")),
            HostedSynthNotice.noSynthesizer(HostedSynthNotice.couldNotStartTwiceWhy("MeloPresto Singer", IllegalStateException("its process stopped")), "MeloPresto Singer"),
            HostedSynthNotice.noSynthesizer(HostedSynthNotice.stoppedWhy("MeloPresto Singer"), "MeloPresto Singer"),
        )
        for (notice in notices) assertFalse(notice.contains("built", ignoreCase = true), notice)
    }

    @Test
    fun theChoiceIsStoredByItsStableIdentityAndTakenUpAgain() {
        chooser().choose(DexedPlugin.identity, presetIndex = 16)
        assertEquals(StoredSynth(DexedPlugin.identity, "Dexed AAP", 16), OutputChoiceStore(keyValue).synth())
        // A new start of the app: the stored synthesizer is started again, with its preset.
        val again = chooser()
        again.resume()
        assertEquals(DexedPlugin.identity, again.state.chosen)
        assertEquals(DexedPlugin to 16, connector.pending.last().let { it.first to it.second })
        assertEquals(16, again.state.presetIndex)
    }

    @Test
    fun aStoredThirdPartySynthesizerThatIsNoLongerInstalledGivesWayToMeloPrestoSingerAndToNoOther() {
        chooser().choose(DexedPlugin.identity)
        connector.installed = listOf(MeloPrestoSingerPlugin, OdinPlugin)
        val again = chooser()
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", again.state.notice)
        again.resume()
        assertEquals(MeloPrestoSingerId, again.state.chosen)
        assertEquals(listOf(DexedPlugin, MeloPrestoSingerPlugin), connector.pending.map { it.first }, "MeloPresto Singer was started, and nothing else")
    }

    @Test
    fun goingToTheBackgroundReleasesTheSynthesizerAndComingBackStartsItAgain() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        val instance = connector.complete(0)
        chooser.suspend()
        assertTrue(instance.closed)
        assertTrue(engine.closed)
        assertEquals(DexedPlugin.identity, chooser.state.chosen, "the choice stands")
        assertFalse(chooser.state.canRetry, "the background is not a failure")
        chooser.resume()
        assertEquals(2, connector.pending.size)
        connector.complete(1)
        assertEquals(DexedPlugin, engine.opened?.first)
        // A bind still under way when the app goes to the background never plays.
        chooser.suspend()
        chooser.resume()
        chooser.suspend()
        assertTrue(connector.complete(2).closed)
    }

    @Test
    fun losingAudioFocusSilencesTheSynthesizerAndEndsItsNotes() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        val before = allOffs
        chooser.audioFocus(held = false)
        assertEquals(before + 1, allOffs)
        assertEquals("Another app has taken the sound. Dexed AAP is silent until it gives the sound back.", chooser.state.notice)
        assertTrue(chooser.muted)
        chooser.audioFocus(held = true)
        assertFalse(chooser.muted)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aRequestToLowerTheLevelLeavesTheSynthesizerSoundingWithItsNotesHeld() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        val before = allOffs
        chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        assertFalse(chooser.muted, "another app asked only for a lower level")
        assertEquals(before, allOffs, "the held notes go on")
        assertNull(chooser.state.notice)
        chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_GAIN)
        assertFalse(chooser.muted)
        assertEquals(before, allOffs)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aTransientOrLastingLossSilencesTheSynthesizerAndGainRestoresIt() {
        for (loss in listOf(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, AudioManager.AUDIOFOCUS_LOSS)) {
            val chooser = chooser()
            chooser.choose(DexedPlugin.identity)
            connector.complete(connector.pending.lastIndex)
            val before = allOffs
            chooser.audioFocusChanged(loss)
            assertTrue(chooser.muted, "focus change $loss")
            assertEquals(before + 1, allOffs, "focus change $loss ends the held notes")
            assertEquals("Another app has taken the sound. Dexed AAP is silent until it gives the sound back.", chooser.state.notice)
            // A request to lower the level while silent changes nothing.
            chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
            assertTrue(chooser.muted)
            chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_GAIN)
            assertFalse(chooser.muted)
            assertNull(chooser.state.notice)
        }
        // A loss after a request to lower the level silences; the gain after it restores the sound.
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(connector.pending.lastIndex)
        chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        assertTrue(chooser.muted)
        chooser.audioFocusChanged(AudioManager.AUDIOFOCUS_GAIN)
        assertFalse(chooser.muted)
    }

    @Test
    fun afterMeloPrestoSingerStoppedTwiceAndTheJammistLeftAndReturnedItPlaysWithNoNoticeThatNoneCanSound() {
        val chooser = playingMeloPrestoSinger()
        chooser.ended(chooser.generation)
        connector.complete(1)
        chooser.ended(chooser.generation)
        assertTrue(chooser.state.canRetry)
        assertTrue(chooser.state.notice!!.startsWith("No synthesizer can sound: MeloPresto Singer stopped again."))
        // The jammist leaves the app and returns: it is started, and it plays.
        chooser.suspend()
        assertFalse(chooser.state.canRetry)
        assertNull(chooser.state.notice, "in the background nothing can be started from the screen, and nothing says Retry")
        chooser.resume()
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        assertNull(chooser.state.notice, "it is being started: nothing says that none can sound")
        connector.complete(2)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertNull(chooser.state.notice, "it plays: no notice says that none can sound or names Retry")
        assertFalse(chooser.state.canRetry)
    }

    @Test
    fun aSoundOutputThatFailsAtOneReturnToTheForegroundAndOpensAtTheNextLeavesNoNoticeThatNoneCanSound() {
        engine.openReply = MeloPrestoSupportReply
        val chooser = chooser()
        // The app comes to the foreground and the sound output cannot be opened.
        chooser.resume()
        chooser.soundOutputFailed()
        assertEquals("No synthesizer can sound: the sound output could not be opened. $StillPlays Tap Retry to start MeloPresto Singer again.", chooser.state.notice)
        assertTrue(chooser.state.canRetry)
        // The jammist leaves and returns; this time the output opens and the synthesizer plays.
        chooser.suspend()
        chooser.resume()
        connector.complete(connector.pending.lastIndex)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertNull(chooser.state.notice)
        assertFalse(chooser.state.canRetry)
    }

    @Test
    fun aSynthesizerThatWaitedForTheSoundOutputWhenTheAppLeftIsNotSaidToWaitOnceItPlays() {
        val chooser = chooser()
        chooser.resume()
        connector.pending[0].third(Result.failure(HostedStreamNotReady()))
        assertTrue(chooser.waitingForStream)
        chooser.suspend()
        assertFalse(chooser.waitingForStream, "nothing waits in the background")
        chooser.resume()
        connector.complete(1)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."), chooser.state.status)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aSynthesizerThatStartsPlayingWhileAnotherAppHasTheSoundSaysWhyItIsSilent() {
        val chooser = chooser()
        chooser.resume()
        chooser.audioFocus(held = false)
        assertNull(chooser.state.notice, "nothing plays yet")
        connector.complete(0)
        assertEquals("Another app has taken the sound. MeloPresto Singer is silent until it gives the sound back.", chooser.state.notice)
        chooser.audioFocus(held = true)
        assertNull(chooser.state.notice)
    }

    @Test
    fun whatTookAThirdPartySynthesizersPlaceIsToldUntilTheJammistsNextActWhateverHappensBetween() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.ended(chooser.generation)
        val went = "Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer."
        assertEquals(went, chooser.state.notice)
        connector.pending[1].third(Result.failure(HostedStreamNotReady()))
        assertEquals("The sound output is not ready yet. MeloPresto Singer will start when it is.", chooser.state.notice, "what holds the sound up now is said first")
        chooser.streamReady()
        connector.complete(2)
        assertEquals(went, chooser.state.notice, "and the change of synthesizer is still told once it plays")
        chooser.audioFocus(held = false)
        chooser.audioFocus(held = true)
        assertEquals(went, chooser.state.notice)
        chooser.choose(OdinPlugin.identity)
        assertNull(chooser.state.notice, "until the jammist's next choice")
    }

    private val TookTooLong = "it did not answer within 30 seconds"

    @Test
    fun aStartThatDoesNotAnswerWithinItsDeadlineIsTakenAsNotStartedAndAbandoned() {
        engine.openReply = MeloPrestoSupportReply
        assertEquals(30, StartDeadlineSeconds)
        val chooser = chooser()
        chooser.resume()
        // MeloPresto Singer's process is alive and stuck: the connector never answers (its `prepare` never returns).
        assertEquals(listOf(chooser.generation), deadlines, "every start is given its deadline")
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        chooser.startDeadlinePassed(chooser.generation - 1)
        assertEquals(1, connector.pending.size, "the deadline of an earlier start changes nothing")
        chooser.startDeadlinePassed(deadlines[0])
        assertEquals(2, connector.pending.size, "the one start by itself")
        assertEquals(2, deadlines.size, "which has a deadline of its own")
        assertEquals(
            "MeloPresto Singer could not be started ($TookTooLong). MeloPresto Jammer is starting it again; notes are silent until it is ready.",
            chooser.state.notice,
        )
        assertFalse(chooser.state.canRetry)
        // The second start does not answer either: no synthesizer can sound, and Retry is offered.
        chooser.startDeadlinePassed(deadlines[1])
        assertEquals(2, connector.pending.size, "nothing more is started by itself")
        assertEquals(
            "No synthesizer can sound: MeloPresto Singer could not be started, also at a second try ($TookTooLong). $StillPlays Tap Retry to start MeloPresto Singer again.",
            chooser.state.notice,
        )
        assertTrue(chooser.state.canRetry)
        assertEquals("No synthesizer plays. Notes are silent; each is still recorded and sent to a chosen MIDI destination.", chooser.state.status)
        // The stuck calls return at last: each abandoned instance is closed, and nothing on the screen changes.
        val late = connector.complete(0)
        val later = connector.complete(1)
        assertTrue(late.closed && later.closed, "an abandoned start that answers is closed")
        assertTrue(chooser.state.canRetry)
        assertEquals(0, started, "and never plays")
        // Or its process dies and the stuck call fails: nothing changes either.
        chooser.retry()
        chooser.startDeadlinePassed(deadlines[2])
        connector.fail(2, "the plug-in's process stopped")
        assertEquals(4, connector.pending.size, "Retry's start and its one start by itself")
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status)
        connector.complete(3)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertEquals(1, started)
        // A deadline that passes after the start answered changes nothing.
        chooser.startDeadlinePassed(deadlines[3])
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        assertEquals(4, connector.pending.size)
    }

    @Test
    fun aThirdPartySynthesizerThatDoesNotAnswerWithinItsDeadlineGivesWayToMeloPrestoSinger() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        chooser.startDeadlinePassed(chooser.generation)
        assertEquals(MeloPrestoSingerId, chooser.state.chosen)
        assertEquals("Dexed AAP could not be started ($TookTooLong). MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        assertEquals(listOf(DexedPlugin, MeloPrestoSingerPlugin), connector.pending.map { it.first })
        assertTrue(connector.complete(0).closed, "Dexed's instance, when its stuck start returns, is closed")
        connector.complete(1)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
    }

    @Test
    fun aDeadlineChangesNothingWhileTheSynthesizerWaitsForTheSoundOutputOrTheAppIsInTheBackground() {
        val chooser = chooser()
        chooser.resume()
        val first = chooser.generation
        connector.pending[0].third(Result.failure(HostedStreamNotReady()))
        chooser.startDeadlinePassed(first)
        assertTrue(chooser.waitingForStream, "it waits for the sound output; that is no failure to start")
        assertEquals(1, connector.pending.size)
        chooser.streamReady()
        val second = chooser.generation
        chooser.suspend()
        chooser.startDeadlinePassed(second)
        assertEquals(2, connector.pending.size, "nothing is started in the background")
        assertFalse(chooser.state.canRetry)
    }

    @Test
    fun whatWasToldBeforeTheJammistLeftTheAppIsNotToldAgainOnTheReturn() {
        engine.openReply = MeloPrestoSupportReply
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.ended(chooser.generation)
        connector.complete(1)
        assertEquals("Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
        // Leaving the app after the notice has been read is an act of the jammist: on the return the old notice is gone, also after another app took the sound.
        now += NoticeReadMillis
        chooser.suspend()
        chooser.resume()
        assertNull(chooser.state.notice)
        connector.complete(2)
        assertNull(chooser.state.notice)
        chooser.audioFocus(held = false)
        chooser.audioFocus(held = true)
        assertNull(chooser.state.notice)
        // The same for a start by itself that was told.
        chooser.ended(chooser.generation)
        connector.complete(3)
        assertEquals("MeloPresto Singer stopped, and MeloPresto Jammer started it again.", chooser.state.notice)
        now += NoticeReadMillis
        chooser.suspend()
        chooser.resume()
        connector.complete(4)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aNoticeThatHasNotBeenOnTheScreenForFiveSecondsSurvivesLeavingTheApp() {
        engine.openReply = MeloPrestoSupportReply
        assertEquals(5_000L, NoticeReadMillis)
        val went = "Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer."
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.ended(chooser.generation)
        connector.complete(1)
        assertEquals(went, chooser.state.notice)
        // A call screen covers the app one second later: the jammist has had no time to read the notice.
        now += 1_000
        chooser.suspend()
        chooser.resume()
        assertEquals(went, chooser.state.notice, "shown again at the return")
        connector.complete(2)
        assertEquals(went, chooser.state.notice)
        // The five seconds are counted anew from the return: 4.999 s more is still too short.
        now += NoticeReadMillis - 1
        chooser.suspend()
        chooser.resume()
        connector.complete(3)
        assertEquals(went, chooser.state.notice)
        // Five seconds on the screen, and then the app is left: it is not told again.
        now += NoticeReadMillis
        chooser.suspend()
        chooser.resume()
        connector.complete(4)
        assertNull(chooser.state.notice)
    }

    @Test
    fun timeDuringWhichANoticeIsHiddenBehindAMorePressingOneDoesNotCountAsRead() {
        engine.openReply = MeloPrestoSupportReply
        val went = "Dexed AAP stopped. MeloPresto Jammer went to MeloPresto Singer."
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.ended(chooser.generation)
        connector.complete(1)
        now += 1_000
        // Another app takes the sound: its notice is shown in place of the first, for a long while.
        chooser.audioFocus(held = false)
        assertEquals("Another app has taken the sound. MeloPresto Singer is silent until it gives the sound back.", chooser.state.notice)
        now += 60_000
        chooser.suspend()
        chooser.audioFocus(held = true)
        chooser.resume()
        connector.complete(2)
        assertEquals(went, chooser.state.notice, "it was on the screen for one second in all: it is told at the return")
        // An act of the jammist clears it whatever its age.
        chooser.choose(OdinPlugin.identity)
        assertNull(chooser.state.notice)
    }

    @Test
    fun aYoungNoticeOfAStartByItselfOrOfEndedNotesSurvivesLeavingTheAppToo() {
        val chooser = playingMeloPrestoSinger()
        chooser.ended(chooser.generation)
        connector.complete(1)
        val again = "MeloPresto Singer stopped, and MeloPresto Jammer started it again."
        assertEquals(again, chooser.state.notice)
        now += 2_000
        chooser.suspend()
        chooser.resume()
        connector.complete(2)
        assertEquals(again, chooser.state.notice)
        now += NoticeReadMillis
        chooser.suspend()
        chooser.resume()
        connector.complete(3)
        assertNull(chooser.state.notice)
    }

    private class InstanceWhoseCloseBlocks : HostedSynthInstance {
        val entered = java.util.concurrent.CountDownLatch(1)
        val release = java.util.concurrent.CountDownLatch(1)
        @Volatile var closedBy: Thread? = null
        @Volatile var closed = false
        override val umpCapacityWords = 64
        override val presetNames = emptyList<String>()
        override val sampleRate = 48_000
        override fun addUmp(words: IntArray, offset: Int, count: Int) = Unit
        override fun process(left: FloatArray, right: FloatArray) = true
        override fun close() {
            closedBy = Thread.currentThread()
            entered.countDown()
            // A call into a plug-in app that is slow to answer.
            release.await(20, java.util.concurrent.TimeUnit.SECONDS)
            closed = true
        }
    }

    @Test
    fun anAbandonedStartThatAnswersLateIsClosedAwayFromTheCallersThread() {
        // The chooser as the app builds it: abandoned instances are closed on a thread of their own.
        val chooser = JammerSynthChooser(
            engine = engine, connector = connector, store = OutputChoiceStore(keyValue), profilesJson = { "[profiles]" },
            allOff = {}, startOutput = { _, _ -> started += 1 }, startBegan = { deadlines += it },
        ).apply { refresh() }
        chooser.resume()
        chooser.startDeadlinePassed(deadlines[0])
        // The stuck start returns at last, with an instance whose close does not come back.
        val late = InstanceWhoseCloseBlocks()
        connector.pending[0].third(Result.success(late))
        // The answer was handed over and the call came back while the close is still under way, on another thread.
        assertTrue(late.entered.await(10, java.util.concurrent.TimeUnit.SECONDS), "the abandoned instance is closed")
        assertFalse(late.closed, "its close has not returned, and the caller is not waiting for it")
        assertTrue(late.closedBy != null && late.closedBy !== Thread.currentThread(), "closed by ${late.closedBy?.name}, not by the caller's thread")
        assertTrue(late.closedBy!!.isDaemon)
        assertEquals("Starting MeloPresto Singer. Notes are silent until it is ready.", chooser.state.status, "the start by itself goes on meanwhile")
        connector.complete(1)
        assertTrue(chooser.state.status.startsWith("MeloPresto Singer plays."))
        late.release.countDown()
    }

    @Test
    fun whatHappensWhileTheAppIsAwayIsToldOnTheReturn() {
        val chooser = chooser()
        chooser.choose(DexedPlugin.identity)
        connector.complete(0)
        chooser.suspend()
        // Dexed's app is removed while MeloPresto Jammer is in the background.
        connector.installed = listOf(MeloPrestoSingerPlugin, OdinPlugin)
        chooser.refresh()
        chooser.resume()
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice, "the jammist has not seen it yet")
        connector.complete(1)
        assertEquals("Dexed AAP is no longer installed. MeloPresto Jammer went to MeloPresto Singer.", chooser.state.notice)
    }

    /**
     * After every event, in any order, what the screen shows agrees with itself: one status; while a
     * synthesizer plays no notice says that none can sound or names "Retry"; and "Retry" is shown, and the
     * notice names it, exactly when nothing sounds, nothing is starting, and the app is in the foreground,
     * where a start is possible.
     */
    @Test
    fun overRandomSequencesOfEventsTheNoticeTheStatusAndRetryAlwaysAgree() {
        val names = listOf(
            "resume", "suspend", "choose", "retry", "ended", "ended late", "rate changed", "reopen takes long", "stream ready",
            "sound output failed", "focus lost", "focus held", "installed changes", "start succeeds", "start fails",
            "start finds no stream", "an old start answers", "held notes ended", "start refused by the selection",
            "the start's deadline passes", "an earlier start's deadline passes", "one second passes", "five seconds pass",
            "five seconds pass and the jammist leaves",
        )
        var playedAtLeastOnce = 0
        var noneCouldSound = 0
        // How often the sequences reached each state the properties are about.
        var gaveWay = 0
        var gaveWayToldAgainWhilePlaying = 0
        var startsByThemselves = 0
        var retriesTapped = 0
        var startsPastTheirDeadline = 0
        var survivedALeave = 0
        var clearedByALeave = 0
        for (seed in 0 until 400) {
            val random = kotlin.random.Random(seed)
            val engine = HostedSynthEngineFake().apply { openReply = MeloPrestoSupportReply }
            val connector = HostedSynthConnectorFake()
            var endedNotes = 0L
            var clock = 1_000_000L
            // Since when the sentence that one gave way has been on the screen without a break, in the foreground.
            var gaveWayOnScreenSince: Long? = null
            // A third-party synthesizer gave way since the sentence was last cleared; its sentence may not have been shown yet
            // (a more pressing notice can stand in its place from the first moment).
            var oneGaveWaySinceCleared = false
            val deadlines = mutableListOf<Int>()
            val chooser = JammerSynthChooser(
                engine = engine, connector = connector, store = OutputChoiceStore(KeyValueFake()), profilesJson = { "[profiles]" },
                allOff = {}, startOutput = { _, _ -> }, heldNotesEnded = { endedNotes }, startBegan = { deadlines += it },
                inBackground = { work -> work() }, nowMs = { clock },
            ).apply { refresh() }
            var foreground = false
            // The sentence that a third-party synthesizer gave way, while it must still be told: from when it is first shown to the jammist's next act.
            var toldThatOneGaveWay: String? = null
            val answered = mutableSetOf<Int>()
            val trail = StringBuilder("seed $seed:")
            fun unanswered() = connector.pending.indices.filter { it !in answered }
            repeat(80) {
                val opensBefore = connector.pending.size
                val chosenBefore = chooser.state.chosen
                val toldBefore = toldThatOneGaveWay
                val event = random.nextInt(names.size)
                trail.append(' ').append(names[event])
                when (event) {
                    0 -> { chooser.resume(); foreground = true }
                    1, 23 -> {
                        if (event == 23) clock += NoticeReadMillis
                        // Leaving the app clears the sentence only if it has been on the screen for five seconds without a break.
                        val read = gaveWayOnScreenSince?.let { clock - it >= NoticeReadMillis } == true
                        chooser.suspend()
                        if (foreground && toldThatOneGaveWay != null) {
                            if (read) { toldThatOneGaveWay = null; oneGaveWaySinceCleared = false; clearedByALeave += 1 } else survivedALeave += 1
                        }
                        foreground = false
                    }
                    2 -> {
                        chooser.choose(listOf(MeloPrestoSingerId, MeloPrestoSynthId, DexedPlugin.identity, OdinPlugin.identity, "aap:gone.app/none")[random.nextInt(5)])
                        foreground = true
                        toldThatOneGaveWay = null
                        oneGaveWaySinceCleared = false
                    }
                    // "Retry" is a control on the screen: it can be tapped only while it is shown.
                    3 -> if (chooser.state.canRetry) { chooser.retry(); retriesTapped += 1; toldThatOneGaveWay = null; oneGaveWaySinceCleared = false }
                    4 -> chooser.ended(chooser.generation)
                    5 -> chooser.ended(chooser.generation - 1)
                    6 -> chooser.rateChanged(chooser.generation)
                    7 -> chooser.reopenTakingLong(chooser.generation)
                    8 -> chooser.streamReady()
                    9 -> chooser.soundOutputFailed()
                    10 -> chooser.audioFocus(held = false)
                    11 -> chooser.audioFocus(held = true)
                    12 -> {
                        connector.installed = listOf(MeloPrestoSingerPlugin, MeloPrestoSynthPlugin, DexedPlugin, OdinPlugin).filter { random.nextInt(4) != 0 }
                        connector.unavailableReason = if (connector.installed.isEmpty()) "the host library could not be loaded" else null
                        chooser.refresh()
                    }
                    13 -> unanswered().lastOrNull()?.let { answered += it; connector.complete(it) }
                    14 -> unanswered().lastOrNull()?.let { answered += it; connector.fail(it, "its process stopped") }
                    15 -> unanswered().lastOrNull()?.let { answered += it; connector.pending[it].third(Result.failure(HostedStreamNotReady())) }
                    16 -> unanswered().firstOrNull()?.let { answered += it; connector.complete(it) }
                    17 -> { endedNotes += 1; chooser.lookForEndedNotes() }
                    18 -> unanswered().lastOrNull()?.let {
                        answered += it
                        engine.refusal = "the selection refuses this plug-in"
                        connector.complete(it)
                        engine.refusal = null
                    }
                    19 -> {
                        // The start that is under way has not answered within its deadline.
                        val wasStarting = chooser.state.status.let { it.startsWith("Starting ") || it.startsWith("Opening ") }
                        val generationBefore = chooser.generation
                        chooser.startDeadlinePassed(generationBefore)
                        if (wasStarting) {
                            startsPastTheirDeadline += 1
                            assertTrue(chooser.generation != generationBefore, "the start past its deadline is abandoned: its answer is for an earlier generation\n$trail")
                            val stillStarting = chooser.state.status.let { it.startsWith("Starting ") || it.startsWith("Opening ") }
                            assertTrue(!stillStarting || connector.pending.size == opensBefore + 1, "past its deadline the same start is still said to be starting\n$trail")
                        } else {
                            assertEquals(generationBefore, chooser.generation, "a deadline with no start under way changes nothing\n$trail")
                        }
                    }
                    20 -> chooser.startDeadlinePassed(chooser.generation - 1)
                    21 -> clock += 1_000
                    22 -> clock += NoticeReadMillis
                }
                assertEquals(connector.pending.size, deadlines.size, "every start asked of the connector is given a deadline\n$trail")
                val state = chooser.state
                if (event != 2 && chosenBefore != MeloPrestoSingerId && state.chosen == MeloPrestoSingerId) oneGaveWaySinceCleared = true
                val told = "$trail\nstatus: ${state.status}\nnotice: ${state.notice}\nRetry shown: ${state.canRetry}"
                val nothing = state.status == HostedSynthNotice.NoSynthesizerPlays
                val starting = state.status.startsWith("Starting ") || state.status.startsWith("Opening ")
                val waiting = state.status.startsWith("The sound output has not started.")
                val plays = !nothing && state.status.contains(" plays")
                assertEquals(1, listOf(nothing, starting, waiting, plays).count { it }, "one status\n$told")
                val saysNoneCanSound = state.notice?.contains("No synthesizer can sound") == true
                val namesRetry = state.notice?.contains("Retry") == true
                if (plays) {
                    assertFalse(saysNoneCanSound, "a synthesizer plays, and the notice says none can sound\n$told")
                    assertFalse(namesRetry || state.canRetry, "a synthesizer plays, and Retry is shown or named\n$told")
                }
                assertEquals(nothing && foreground, state.canRetry, "Retry is shown exactly when nothing sounds, nothing is starting and a start is possible\n$told")
                assertEquals(state.canRetry, saysNoneCanSound, "the notice says that none can sound exactly when Retry is shown\n$told")
                assertEquals(state.canRetry, namesRetry, "the notice names Retry exactly when Retry is shown\n$told")
                if (state.notice?.contains("is starting it again") == true) assertTrue(starting, "said to be starting again while it is not\n$told")
                if (state.notice?.contains("is being opened again") == true) assertTrue(starting, "said to be opened again while it is not\n$told")
                if (state.notice?.contains("is not ready yet") == true) assertTrue(waiting, "said to wait for the sound output while it does not\n$told")
                if (state.notice?.contains("has taken the sound") == true) assertTrue(plays && chooser.muted, "said to be silenced by another app while it is not\n$told")
                assertEquals(waiting, chooser.waitingForStream, "the status and the wait for the stream agree\n$told")
                assertTrue(connector.pending.size - opensBefore <= 1, "one event started more than one synthesizer\n$told")
                if (plays) playedAtLeastOnce += 1
                if (state.canRetry) noneCouldSound += 1
                // A third-party synthesizer that gave way: the notice names it and says where MeloPresto Jammer went, MeloPresto Singer is
                // the choice, and the same sentence is told again whenever a synthesizer plays with the sound held, until the jammist's next act.
                val wentTo = Regex("(Dexed AAP|Odin2 AAP|OB-Xf AAP) (stopped|is no longer installed|could not be started \\([^)]*\\))\\. MeloPresto Jammer went to MeloPresto Singer\\.")
                val saysOneGaveWay = wentTo.find(state.notice.orEmpty())?.value
                if (state.notice?.contains("went to MeloPresto Singer") == true) {
                    assertNotNull(saysOneGaveWay, "a notice that MeloPresto Jammer went to MeloPresto Singer names the synthesizer and what happened to it\n$told")
                    assertEquals(MeloPrestoSingerId, state.chosen, "it says MeloPresto Jammer went to MeloPresto Singer, and MeloPresto Singer is not the choice\n$told")
                    if (toldThatOneGaveWay == null) {
                        // A sentence that was cleared (by an act, or by a leave after it was read) is never told again: one that
                        // appears now is of a synthesizer that gave way since then.
                        assertTrue(oneGaveWaySinceCleared, "told again after it was cleared (before this event it was ${toldBefore ?: "not told"})\n$told")
                        gaveWay += 1
                    }
                    if (toldThatOneGaveWay != saysOneGaveWay) gaveWayOnScreenSince = null
                    toldThatOneGaveWay = saysOneGaveWay
                }
                val onScreen = foreground && toldThatOneGaveWay != null && state.notice.orEmpty().contains(toldThatOneGaveWay!!)
                gaveWayOnScreenSince = if (onScreen) gaveWayOnScreenSince ?: clock else null
                if (toldThatOneGaveWay != null && plays && !chooser.muted) {
                    assertTrue(state.notice.orEmpty().contains(toldThatOneGaveWay!!), "what took the third-party synthesizer's place is no longer told, before any act of the jammist\n$told")
                    gaveWayToldAgainWhilePlaying += 1
                }
                if (state.notice?.contains("is starting it again") == true) startsByThemselves += 1
            }
            // An unanswered start cannot stay "starting" past its deadline: after at most three deadlines in a row (a third-party
            // synthesizer, MeloPresto Singer in its place, and its one start by itself) nothing is said to be starting.
            repeat(3) { chooser.startDeadlinePassed(chooser.generation) }
            val end = chooser.state.status
            assertFalse(end.startsWith("Starting ") || end.startsWith("Opening "), "still starting after three deadlines in a row\n$trail\nstatus: $end")
        }
        // The sequences reached the states the properties are about, many times.
        assertTrue(playedAtLeastOnce > 1000 && noneCouldSound > 1000, "played $playedAtLeastOnce times, none could sound $noneCouldSound times")
        // Measured with these 400 seeds: played 1,579; none could sound 5,637; gave way 242; told again 93; starts by
        // themselves 1,097; Retry tapped 228; starts past their deadline 232; the sentence that one gave way survived a
        // leave 102 times and was cleared by one 42 times. Each floor is about two thirds of its count.
        assertTrue(gaveWay > 150, "a third-party synthesizer gave way $gaveWay times")
        assertTrue(gaveWayToldAgainWhilePlaying > 60, "what took its place was told again while a synthesizer played $gaveWayToldAgainWhilePlaying times")
        assertTrue(startsByThemselves > 700, "a start by itself was under way $startsByThemselves times")
        assertTrue(retriesTapped > 150, "Retry was tapped $retriesTapped times")
        assertTrue(startsPastTheirDeadline > 150, "a start passed its deadline $startsPastTheirDeadline times")
        assertTrue(survivedALeave > 65, "the sentence that one gave way survived a leave $survivedALeave times")
        assertTrue(clearedByALeave > 25, "the sentence that one gave way was cleared by a leave $clearedByALeave times")
    }

    @Test
    fun aStoredSynthesizerIdentityThatIsNotAPlugInsIsDroppedAndMeloPrestoSingerStartsWithNoNotice() {
        for (identity in listOf("built-in", "", "aap:", "aap:/urn:x", "aap:org.example.app/", "aap:org.example.app", "AAP:org.example.app/urn:x", "aap: org.example.app/urn:x", "midi:org.example/0")) {
            // Written under the rule in force, as a hand-edited or damaged store would hold it.
            val keyValue = KeyValueFake(
                mutableMapOf(
                    "format" to OutputChoiceStore.Format, "synth.identity" to identity, "synth.label" to "Built-in", "synth.preset" to "3",
                    "midi.identity" to "midi:x", "midi.label" to "A port", "receiver.midi:x" to "{}",
                ),
            )
            val connector = HostedSynthConnectorFake()
            val chooser = JammerSynthChooser(HostedSynthEngineFake(), connector, OutputChoiceStore(keyValue), { "[profiles]" }, {}, { _, _ -> }).apply { refresh() }
            assertEquals(MeloPrestoSingerId, chooser.state.chosen, "stored identity '$identity'")
            assertEquals("MeloPresto Singer", chooser.state.chosenName)
            assertNull(chooser.state.notice, "no notice names what was stored ('$identity')")
            chooser.resume()
            assertEquals(listOf(MeloPrestoSingerPlugin to OutputChoiceStore.NoPreset), connector.pending.map { it.first to it.second }, "MeloPresto Singer starts, with the sound it loads")
            assertNull(chooser.state.notice)
            assertEquals(
                mapOf("format" to OutputChoiceStore.Format, "midi.identity" to "midi:x", "midi.label" to "A port", "receiver.midi:x" to "{}"),
                keyValue.values,
                "what was stored of the synthesizer is dropped, and nothing else",
            )
        }
        // A well-formed identity of a plug-in that is not installed is still named: it was a real choice.
        assertTrue(OutputChoiceStore.isPlugInIdentity(DexedPlugin.identity) && OutputChoiceStore.isPlugInIdentity(MeloPrestoSingerId) && OutputChoiceStore.isPlugInIdentity(OdinPlugin.identity))
    }
}

class HostedAudioFocusTest {
    @Test
    fun eachFocusChangeHasOneMeaning() {
        assertEquals(HostedFocus.Held, hostedFocusAfter(AudioManager.AUDIOFOCUS_GAIN))
        assertEquals(HostedFocus.NotHeld, hostedFocusAfter(AudioManager.AUDIOFOCUS_LOSS))
        assertEquals(HostedFocus.NotHeld, hostedFocusAfter(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT))
        assertEquals(HostedFocus.NoChange, hostedFocusAfter(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK))
        assertEquals(HostedFocus.NoChange, hostedFocusAfter(AudioManager.AUDIOFOCUS_NONE))
    }
}

/** MIDI destinations, faked. */
private class MidiDestinationConnectorFake : MidiDestinationConnector {
    var present = listOf(
        MidiPortDestination("midi:virtual|Example|Synth A||MIDI1_BYTES|0", "Synth A", 0, "", MidiPortTarget("Synth A", "1.0", "android-midi:4:MIDI1_BYTES", "MIDI1_BYTES")),
        MidiPortDestination("midi:usb|Example|Keys B|SN7|MIDI1_BYTES|1", "Keys B", 1, "Out 2", MidiPortTarget("Keys B", "", "android-midi:9:MIDI1_BYTES", "MIDI1_BYTES")),
    )
    val pending = mutableListOf<Pair<MidiPortDestination, (Result<RealtimePacketSink>) -> Unit>>()
    override fun destinations(): List<MidiPortDestination> = present
    override fun open(destination: MidiPortDestination, result: (Result<RealtimePacketSink>) -> Unit) {
        pending += destination to result
    }
}

private class MarkedSinkFake : RealtimePacketSink {
    val sent = mutableListOf<Pair<List<Int>, Boolean>>()
    var closed = false
    /** The device has gone: every send throws what Android's MIDI port throws then. */
    var gone = false
    override fun send(packet: ByteArray) = send(packet, false)
    override fun send(packet: ByteArray, afterNoteOn: Boolean) {
        if (gone) throw java.io.IOException("the MIDI device has gone")
        sent += packet.map { it.toInt() and 0xFF } to afterNoteOn
    }
    override fun close() { closed = true }
}

private const val NothingText = """{"kind":"nothing"}"""
private const val KeyNumbersText = """{"kind":"key_numbers_alone"}"""
private const val MpeText = """{"kind":"mpe_synthesizer"}"""
private const val MpePortText = """{"kind":"profile","profile_id":"mpe-port"}"""

/** The engine's list of receivers, as the engine writes it: each `receiver` is the statement's JSON as one text. */
private const val RoutesReply =
    """[{"receiver":"{\"kind\":\"nothing\"}","label":"The destination's name decides"},""" +
        """{"receiver":"{\"kind\":\"key_numbers_alone\"}","label":"Key numbers alone"},""" +
        """{"receiver":"{\"kind\":\"mpe_synthesizer\"}","label":"MPE synthesizer"},""" +
        """{"receiver":"{\"kind\":\"profile\",\"profile_id\":\"mpe-port\"}","label":"MPE port"}]"""

/** A reply to an open, as the engine writes it. */
private fun openReply(
    route: String = "mpe",
    profile: String? = "mpe-port",
    reason: String = "MIDI 1 and MPE are confirmed",
    inEffect: String? = MpePortText,
    decidedBy: String = "port_name",
    notUsed: String? = null,
    /** The entry the port was opened with: the one stated, or the one that states nothing. */
    stated: String = if (decidedBy == "user") inEffect!! else NothingText,
): String {
    val text = { value: String? -> if (value == null) "null" else org.json.JSONObject.quote(value) }
    return """{"mode":"Mpe","route":"$route","profile":${text(profile)},"reason":${text(reason)},""" +
        """"setup":[{"bytes":[176,101,0],"after_note_on":false}],"receiver_in_effect":${text(inEffect)},""" +
        """"receiver_decided_by":"$decidedBy","receiver_stated":${text(stated)},"stored_receiver_not_used":${text(notUsed)}}"""
}

private class MarkedMidiPortEngineFake : MidiPortEngine {
    var opened: List<String>? = null
    /** The receiver statement handed to each open, in order. */
    val receivers = mutableListOf<String>()
    var reply: (String) -> String = { openReply() }
    val taken = ArrayDeque<String>()
    var closeReply = "[]"
    var closes = 0
    override fun openJson(name: String, version: String, route: String, transport: String, profilesJson: String, receiverJson: String): String {
        opened = listOf(name, version, route, transport, profilesJson)
        receivers += receiverJson
        return reply(receiverJson)
    }
    /** When set, the list of receivers cannot be read, for this reason. */
    var routesFailure: String? = null
    var routeList = RoutesReply
    val routeQueries = mutableListOf<List<String>>()
    override fun routesJson(name: String, version: String, route: String, transport: String, profilesJson: String): String {
        routeQueries += listOf(name, version, route, transport, profilesJson)
        return routesFailure?.let { throw IllegalStateException(it) } ?: routeList
    }
    override fun takeJson(): String = taken.removeFirstOrNull() ?: "[]"
    override fun closeJson(): String { closes += 1; return closeReply }
}

class MidiDestinationChooserTest {
    private val engine = MarkedMidiPortEngineFake()
    private val connector = MidiDestinationConnectorFake()
    private val keyValue = KeyValueFake()
    private val outputs = mutableListOf<JammerMidiPortOutput>()
    /** What each started output calls when a send to its destination fails. */
    private val lost = mutableListOf<() -> Unit>()

    private fun chooser() = JammerMidiDestinationChooser(
        engine = engine,
        connector = connector,
        store = OutputChoiceStore(keyValue),
        profilesJson = { "[profiles]" },
        startOutput = { output, whenLost -> outputs += output; lost += whenLost },
    ).apply { refresh() }

    @Test
    fun eachWritablePortIsListedWithItsNameAndItsNumberAndNoneIsChosenAtFirst() {
        val state = chooser().state
        assertEquals(
            listOf(
                MidiDestinationOption(null, "None"),
                MidiDestinationOption("midi:virtual|Example|Synth A||MIDI1_BYTES|0", "Synth A, port 0, MIDI 1.0"),
                MidiDestinationOption("midi:usb|Example|Keys B|SN7|MIDI1_BYTES|1", "Keys B, port 1 (Out 2), MIDI 1.0"),
            ),
            state.options,
        )
        assertNull(state.chosen)
        assertEquals("No MIDI destination is chosen.", state.status)
    }

    @Test
    fun thePacketsSentToAChosenDestinationAreTheEnginesWithEachMarkKept() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        assertEquals(listOf("Synth A", "1.0", "android-midi:4:MIDI1_BYTES", "MIDI1_BYTES", "[profiles]"), engine.opened)
        assertEquals(listOf(listOf(176, 101, 0) to false), sink.sent, "the setup first")
        engine.taken += """[{"bytes":[145,69,102],"after_note_on":false},{"bytes":[225,22,63],"after_note_on":true}]"""
        outputs.single().pump()
        assertEquals(listOf(listOf(145, 69, 102) to false, listOf(225, 22, 63) to true), sink.sent.drop(1))
        assertEquals(
            "Synth A, port 0, MIDI 1.0 is sent each note with its own pitch (profile mpe-port). The destination's name decided the receiver: MPE port. Reason: MIDI 1 and MPE are confirmed.",
            chooser.state.status,
        )
        assertEquals(StoredMidiDestination(connector.present[0].identity, "Synth A, port 0, MIDI 1.0"), OutputChoiceStore(keyValue).midiDestination())
    }

    @Test
    fun choosingTheDestinationThatAlreadyPlaysOpensNothingAgain() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        chooser.choose(connector.present[0].identity) // a second tap while it is still opening
        assertEquals(1, connector.pending.size, "one opening")
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        chooser.choose(connector.present[0].identity) // and a tap once it plays
        assertEquals(1, connector.pending.size, "the port is not opened again")
        assertFalse(sink.closed, "nor closed")
        assertEquals(0, engine.closes)
        assertEquals(listOf(listOf(176, 101, 0) to false), sink.sent, "its receiver was prepared once")
    }

    @Test
    fun statingTheReceiverAlreadyInEffectOpensNothingAgain() {
        engine.reply = { openReply(inEffect = MpeText, decidedBy = "user") }
        OutputChoiceStore(keyValue).saveMidiReceiver(connector.present[0].identity, MpeText)
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        chooser.chooseRoute(MpeText)
        assertEquals(1, connector.pending.size)
        assertFalse(sink.closed)
    }

    @Test
    fun aDestinationRemovedWhileChosenLeavesNoneChosenAndSaysSo() {
        val chooser = chooser()
        chooser.choose(connector.present[1].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        connector.present = connector.present.take(1)
        chooser.refresh()
        assertNull(chooser.state.chosen, "never the other device")
        assertEquals("Keys B, port 1 (Out 2), MIDI 1.0 was removed. No MIDI destination is chosen.", chooser.state.notice)
        assertTrue(sink.closed)
        assertNull(OutputChoiceStore(keyValue).midiDestination())
        assertEquals(0, connector.pending.size - 1, "nothing else was opened")
    }

    @Test
    fun aDestinationWhoseDeviceHasGoneIsStillClosedAndNoneIsThenChosen() {
        val chooser = chooser()
        chooser.choose(connector.present[1].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        // The device is unplugged: the port refuses every packet, the releases of held notes included.
        sink.gone = true
        engine.closeReply = """[{"bytes":[129,69,0],"after_note_on":false}]"""
        connector.present = connector.present.take(1)
        chooser.refresh()
        assertTrue(sink.closed, "the port is closed although its last packets could not be sent")
        assertNull(chooser.state.chosen)
        assertEquals("Keys B, port 1 (Out 2), MIDI 1.0 was removed. No MIDI destination is chosen.", chooser.state.notice)
        assertNull(OutputChoiceStore(keyValue).midiDestination())
    }

    @Test
    fun aSendThatFailsIsNotThrownOutOfThePump() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        sink.gone = true
        engine.taken += """[{"bytes":[145,69,102],"after_note_on":false}]"""
        assertFalse(outputs.single().pump(), "the pump says the destination refused a packet")
    }

    @Test
    fun aSendThatFailsWhileNotesArePlayedLeavesNoneChosenAndSaysSo() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        // The pump found that the port refuses packets, before Android said the device was removed.
        sink.gone = true
        lost.single()()
        assertNull(chooser.state.chosen)
        assertEquals("Synth A, port 0, MIDI 1.0 was removed. No MIDI destination is chosen.", chooser.state.notice)
        assertTrue(sink.closed)
        assertNull(OutputChoiceStore(keyValue).midiDestination())
        // The same word from an output that is no longer the choice changes nothing.
        chooser.choose(connector.present[1].identity)
        val next = MarkedSinkFake()
        connector.pending[1].second(Result.success(next))
        lost.first()()
        assertEquals(connector.present[1].identity, chooser.state.chosen)
        assertFalse(next.closed)
    }

    @Test
    fun aDestinationThatRefusesItsSetupIsClosedAndNotChosen() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake().apply { gone = true }
        connector.pending[0].second(Result.success(sink))
        assertNull(chooser.state.chosen)
        assertEquals(
            "Synth A, port 0, MIDI 1.0 could not be opened (the MIDI device has gone). No MIDI destination is chosen.",
            chooser.state.notice,
        )
        assertTrue(sink.closed, "the port is not left open")
        assertEquals(1, engine.closes, "and neither is the engine's output for it")
    }

    @Test
    fun aNewChoiceMadeWhileThePreviousDestinationIsStillOpeningWins() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        chooser.choose(connector.present[1].identity)
        val late = MarkedSinkFake()
        connector.pending[0].second(Result.success(late))
        assertTrue(late.closed)
        assertNull(engine.opened)
        val wanted = MarkedSinkFake()
        connector.pending[1].second(Result.success(wanted))
        assertEquals("Keys B", engine.opened?.first())
        assertFalse(wanted.closed)
    }

    @Test
    fun choosingNoneReleasesAndClosesTheDestination() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        engine.closeReply = """[{"bytes":[129,69,0],"after_note_on":false}]"""
        chooser.choose(null)
        assertEquals(listOf(129, 69, 0) to false, sink.sent.last())
        assertTrue(sink.closed)
        assertEquals("No MIDI destination is chosen.", chooser.state.status)
        assertNull(OutputChoiceStore(keyValue).midiDestination())
    }
}

class MidiReceiverChooserTest {
    private val engine = MarkedMidiPortEngineFake()
    private val connector = MidiDestinationConnectorFake()
    private val keyValue = KeyValueFake()

    private fun chooser() = JammerMidiDestinationChooser(
        engine = engine,
        connector = connector,
        store = OutputChoiceStore(keyValue),
        profilesJson = { "[profiles]" },
        startOutput = { _, _ -> },
    ).apply { refresh() }

    private val listed = listOf(
        MidiRouteOption(NothingText, "The destination's name decides"),
        MidiRouteOption(KeyNumbersText, "Key numbers alone"),
        MidiRouteOption(MpeText, "MPE synthesizer"),
        MidiRouteOption(MpePortText, "MPE port"),
    )

    @Test
    fun routeDropdownUsesTheSelectedDestinationAndShowsItsRecommendedRouteBeforeOpening() {
        engine.routeList = """[{"receiver":${org.json.JSONObject.quote(MpeText)},"label":"MPE","recommended":true},""" +
            """{"receiver":${org.json.JSONObject.quote(KeyNumbersText)},"label":"Key numbers","recommended":false}]"""
        val chooser = chooser()
        assertTrue(engine.routeQueries.isEmpty())
        chooser.choose(connector.present[0].identity)
        assertEquals(MpeText, chooser.state.routeSelected)
        assertEquals(listOf("MPE", "Key numbers"), chooser.state.routes.map { it.label })
        assertEquals("Synth A", engine.routeQueries.last()[0])
        chooser.choose(connector.present[1].identity)
        assertEquals("Keys B", engine.routeQueries.last()[0])
        assertEquals("MIDI1_BYTES", engine.routeQueries.last()[3])
    }

    @Test
    fun choosingTheReceivingSynthDefaultsRouteToItsStrongestListedSupport() {
        val surgeMpe = """{"kind":"profile_route","profile_id":"surge-port","mode":"LegacyMidi1Mpe"}"""
        val surgeBasic = """{"kind":"profile_route","profile_id":"surge-port","mode":"LegacyMidi1Basic"}"""
        engine.routeList = """[{"receiver":${org.json.JSONObject.quote(NothingText)},"label":"MIDI 1.0 key numbers (automatic)","recommended":true,"profile":null,"synth":null},""" +
            """{"receiver":${org.json.JSONObject.quote(surgeMpe)},"label":"Surge XT — MPE","profile":"surge-port","synth":"Surge XT"},""" +
            """{"receiver":${org.json.JSONObject.quote(surgeBasic)},"label":"Surge XT — key numbers","profile":"surge-port","synth":"Surge XT"}]"""
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        assertEquals(listOf("MIDI 1.0 key numbers (automatic)"), chooser.state.routes.map { it.label })
        assertEquals(listOf("Unidentified receiver", "Surge XT"), chooser.state.receivingSynths.map { it.label })
        chooser.chooseReceivingSynth("surge-port")
        assertEquals(surgeMpe, chooser.state.routeSelected)
        assertEquals(listOf("Surge XT — MPE", "Surge XT — key numbers"), chooser.state.routes.map { it.label })
        assertEquals(surgeMpe, OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity))
        val late = MarkedSinkFake()
        connector.pending[0].second(Result.success(late))
        assertTrue(late.closed)
        engine.reply = { openReply(inEffect = surgeMpe, decidedBy = "user") }
        connector.pending[1].second(Result.success(MarkedSinkFake()))
        assertEquals(surgeMpe, engine.receivers.last())
    }

    @Test
    fun anUnconfiguredUmpPortKeepsItsReceiverChooserAndCanStartAfterConfirmation() {
        val native = """{"kind":"midi2_absolute_pitch"}"""
        connector.present = listOf(MidiPortDestination("native", "Native synth", 0, "", MidiPortTarget("Native synth", "", "android-midi:5:UMP", "UMP")))
        engine.routeList = """[{"receiver":${org.json.JSONObject.quote(native)},"label":"MIDI 2.0 synthesizer (absolute per-note pitch)"}]"""
        engine.reply = { stated ->
            check(stated == native) { "receiver support is not confirmed" }
            openReply(route = "midi2_absolute_pitch", profile = null, inEffect = native, decidedBy = "user")
        }
        val chooser = chooser()
        chooser.choose("native")
        val refused = MarkedSinkFake()
        connector.pending[0].second(Result.success(refused))
        assertTrue(refused.closed, "a refused adapter does not retain the Android port")
        assertEquals("native", chooser.state.chosen)
        assertEquals(native, chooser.state.routes.single().receiver)
        assertTrue(chooser.state.status.contains("not sending"))
        assertTrue(chooser.state.notice!!.contains("Choose a Route"))
        chooser.chooseRoute(native)
        connector.pending[1].second(Result.success(MarkedSinkFake()))
        assertEquals(native, chooser.state.receiverInEffect)
        assertTrue(chooser.state.status.contains("own MIDI 2.0 pitch"))
        assertEquals(native, OutputChoiceStore(keyValue).midiReceiver("native"))
        assertNull(chooser.state.notice)
        connector.present = emptyList()
        chooser.refresh()
        assertNull(chooser.state.chosen, "physical removal still clears the destination")
    }

    @Test
    fun theReceiversAreListedAsTheEngineGivesThemAndOnlyWhileADestinationIsChosen() {
        val chooser = chooser()
        assertTrue(chooser.state.routes.isEmpty(), "no destination is chosen")
        chooser.choose(connector.present[0].identity)
        assertEquals(listed, chooser.state.routes)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        assertEquals(listed, chooser.state.routes)
        chooser.choose(null)
        assertTrue(chooser.state.routes.isEmpty())
    }

    @Test
    fun withNothingStatedTheEntryTheEngineSaysIsInEffectIsMarkedAndThePortsNameDecided() {
        engine.reply = { openReply(route = "key_number_only", profile = null, reason = "MIDI 1 is confirmed; no richer tuning facility is confirmed", inEffect = KeyNumbersText) }
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        assertEquals(listOf(""), engine.receivers, "nothing is stated")
        assertEquals(KeyNumbersText, chooser.state.receiverInEffect)
        assertEquals(NothingText, chooser.state.routeSelected, "the menu marks the entry that states nothing")
        assertEquals(
            "Synth A, port 0, MIDI 1.0 is sent key numbers alone. There every note sounds at the nearest key of 12-edo (the octave in 12 equal steps). " +
                "The destination's name decided the receiver: Key numbers alone. Reason: MIDI 1 is confirmed; no richer tuning facility is confirmed.",
            chooser.state.status,
        )
    }

    @Test
    fun aChangedReceiverReleasesHeldNotesReopensThePortAndIsStoredWithTheDestination() {
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val first = MarkedSinkFake()
        connector.pending[0].second(Result.success(first))
        engine.closeReply = """[{"bytes":[128,69,0],"after_note_on":false}]"""
        engine.reply = { openReply(profile = null, reason = "the user states that the receiver is a conforming MPE synthesizer; MIDI 1 and MPE are confirmed", inEffect = MpeText, decidedBy = "user") }
        chooser.chooseRoute(MpeText)
        assertEquals(listOf(128, 69, 0) to false, first.sent.last(), "the held note is released first")
        assertTrue(first.closed)
        assertEquals(2, connector.pending.size, "the port is opened again")
        val second = MarkedSinkFake()
        connector.pending[1].second(Result.success(second))
        assertEquals(listOf("", MpeText), engine.receivers)
        assertEquals(MpeText, chooser.state.receiverInEffect)
        assertEquals(
            "Synth A, port 0, MIDI 1.0 is sent each note with its own pitch. Reason: the user states that the receiver is a conforming MPE synthesizer; MIDI 1 and MPE are confirmed.",
            chooser.state.status,
        )
        assertEquals(MpeText, OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity))
    }

    @Test
    fun theEntryThatStatesNothingReleasesHeldNotesReopensThePortAndLetsTheNameDecideAgain() {
        engine.reply = { stated -> if (stated == MpeText) openReply(profile = null, reason = "the user states that the receiver is a conforming MPE synthesizer; MIDI 1 and MPE are confirmed", inEffect = MpeText, decidedBy = "user") else openReply() }
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        chooser.chooseRoute(MpeText)
        val stated = MarkedSinkFake()
        connector.pending[1].second(Result.success(stated))
        assertEquals(MpeText, chooser.state.routeSelected)
        engine.closeReply = """[{"bytes":[128,69,0],"after_note_on":false}]"""
        chooser.chooseRoute(NothingText)
        assertEquals(listOf(128, 69, 0) to false, stated.sent.last(), "the held note is released first")
        assertTrue(stated.closed)
        assertEquals(3, connector.pending.size, "the port is opened again")
        connector.pending[2].second(Result.success(MarkedSinkFake()))
        assertEquals(NothingText, engine.receivers.last(), "the engine is handed the entry's text as it is")
        assertEquals(NothingText, OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity), "the choice is stored with its destination")
        assertEquals(NothingText, chooser.state.routeSelected)
        assertEquals(MpePortText, chooser.state.receiverInEffect, "the receiver the name matched is in effect")
        assertEquals(
            "Synth A, port 0, MIDI 1.0 is sent each note with its own pitch (profile mpe-port). The destination's name decided the receiver: MPE port. Reason: MIDI 1 and MPE are confirmed.",
            chooser.state.status,
        )
        // Choosing it again while it plays opens nothing again.
        chooser.chooseRoute(NothingText)
        assertEquals(3, connector.pending.size)
    }

    @Test
    fun choosingTheEntryThatStatesNothingReplacesAStoredReceiverThatWasNotUsed() {
        val refused = """{"kind":"profile","profile_id":"mpe-vst3"}"""
        OutputChoiceStore(keyValue).saveMidiReceiver(connector.present[0].identity, refused)
        engine.reply = { openReply(notUsed = "receiver profile mpe-vst3 describes a hosted vst3 plug-in, not a receiver behind a MIDI port") }
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        assertEquals(NothingText, chooser.state.routeSelected)
        chooser.chooseRoute(NothingText)
        assertEquals(NothingText, OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity), "the unused text is replaced")
        assertNull(chooser.state.notice)
    }

    @Test
    fun theStoredReceiverIsTakenUpAgainForItsDestination() {
        chooser().apply {
            choose(connector.present[0].identity)
            connector.pending[0].second(Result.success(MarkedSinkFake()))
            chooseRoute(MpePortText)
        }
        val again = chooser()
        again.resume()
        connector.pending.last().second(Result.success(MarkedSinkFake()))
        assertEquals(MpePortText, engine.receivers.last(), "the stored text is handed back as it was stored")
        assertEquals(StoredMidiDestination(connector.present[0].identity, "Synth A, port 0, MIDI 1.0"), OutputChoiceStore(keyValue).midiDestination())
        // Another destination has its own receiver, and none is stated for it yet.
        again.choose(connector.present[1].identity)
        connector.pending.last().second(Result.success(MarkedSinkFake()))
        assertEquals("", engine.receivers.last())
    }

    @Test
    fun aStoredReceiverTheEngineNoLongerKnowsIsNamedAndThePortsNameDecides() {
        OutputChoiceStore(keyValue).saveMidiReceiver(connector.present[0].identity, """{"kind":"profile","profile_id":"gone-port"}""")
        engine.reply = { openReply(notUsed = "there is no receiver profile gone-port") }
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        assertEquals(
            "The receiver stored for Synth A, port 0, MIDI 1.0 was not used (there is no receiver profile gone-port). The destination's name decided the receiver.",
            chooser.state.notice,
        )
        assertEquals(MpePortText, chooser.state.receiverInEffect, "the entry in effect is the one the port's name decided")
        assertEquals(NothingText, chooser.state.routeSelected, "the port opened with nothing stated")
        assertEquals("""{"kind":"profile","profile_id":"gone-port"}""", OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity), "nothing is chosen in its place")
    }

    @Test
    fun aStoredReceiverTheSelectionRefusesLeavesTheDestinationChosenAndItsReceiverReachable() {
        val refused = """{"kind":"profile","profile_id":"mpe-vst3"}"""
        val why = "receiver profile mpe-vst3 describes a hosted vst3 plug-in, not a receiver behind a MIDI port"
        OutputChoiceStore(keyValue).saveMidiReceiver(connector.present[0].identity, refused)
        engine.reply = { stated -> if (stated == refused) openReply(route = "key_number_only", profile = null, inEffect = KeyNumbersText, notUsed = why) else openReply(inEffect = MpeText, decidedBy = "user") }
        val chooser = chooser()
        chooser.choose(connector.present[0].identity)
        val sink = MarkedSinkFake()
        connector.pending[0].second(Result.success(sink))
        assertEquals(connector.present[0].identity, chooser.state.chosen, "the destination stays chosen")
        assertFalse(sink.closed)
        assertEquals("The receiver stored for Synth A, port 0, MIDI 1.0 was not used ($why). The destination's name decided the receiver.", chooser.state.notice)
        assertEquals(refused, OutputChoiceStore(keyValue).midiReceiver(connector.present[0].identity), "the stored text is kept")
        assertEquals(listed, chooser.state.routes, "the receiver can be changed")
        assertEquals(KeyNumbersText, chooser.state.receiverInEffect)
        chooser.chooseRoute(MpeText)
        connector.pending[1].second(Result.success(MarkedSinkFake()))
        assertNull(chooser.state.notice)
        assertEquals(MpeText, chooser.state.receiverInEffect)
    }

    @Test
    fun routesAreReadOnlyAfterChoosingADestinationAndListingFailureIsVisible() {
        engine.routesFailure = "receiver profiles: expected value at line 1 column 1"
        val chooser = chooser()
        assertTrue(engine.routeQueries.isEmpty())
        chooser.choose(connector.present[0].identity)
        assertEquals(
            "The routes for Synth A, port 0, MIDI 1.0 cannot be listed (receiver profiles: expected value at line 1 column 1).",
            chooser.state.notice,
        )
        assertTrue(chooser.state.routes.isEmpty())
        assertEquals(listOf("Synth A", "1.0", "android-midi:4:MIDI1_BYTES", "MIDI1_BYTES", "[profiles]"), engine.routeQueries.single())
    }

    @Test
    fun aRemovedDestinationClearsTheDestinationAndNothingElse() {
        val chooser = chooser()
        chooser.choose(connector.present[1].identity)
        connector.pending[0].second(Result.success(MarkedSinkFake()))
        chooser.chooseRoute(MpeText)
        connector.pending[1].second(Result.success(MarkedSinkFake()))
        OutputChoiceStore(keyValue).saveSynth(StoredSynth(DexedPlugin.identity, DexedPlugin.displayName, 2))
        connector.present = connector.present.take(1)
        chooser.refresh()
        assertNull(OutputChoiceStore(keyValue).midiDestination())
        assertEquals(MpeText, OutputChoiceStore(keyValue).midiReceiver("midi:usb|Example|Keys B|SN7|MIDI1_BYTES|1"), "the receiver stays with its destination")
        assertEquals(StoredSynth(DexedPlugin.identity, DexedPlugin.displayName, 2), OutputChoiceStore(keyValue).synth())
        assertTrue(chooser.state.routes.isEmpty())
    }
}

class OutputChoicesTest {
    @Test
    fun theSynthesizerAndTheMidiDestinationAreChosenAndStoredIndependently() {
        val keyValue = KeyValueFake()
        val synthEngine = HostedSynthEngineFake()
        val synths = HostedSynthConnectorFake()
        val midiEngine = MarkedMidiPortEngineFake()
        val midi = MidiDestinationConnectorFake()
        val synthChooser = JammerSynthChooser(synthEngine, synths, OutputChoiceStore(keyValue), { "[]" }, {}, { _, _ -> }).apply { refresh() }
        val midiChooser = JammerMidiDestinationChooser(midiEngine, midi, OutputChoiceStore(keyValue), { "[]" }, { _, _ -> }).apply { refresh() }

        midiChooser.choose(midi.present[0].identity)
        midi.pending[0].second(Result.success(MarkedSinkFake()))
        assertEquals(MeloPrestoSingerId, synthChooser.state.chosen, "choosing a MIDI destination leaves the synthesizer as it was")
        assertEquals(MeloPrestoSingerId, OutputChoiceStore(keyValue).synth().identity)

        synthChooser.choose(DexedPlugin.identity)
        synths.complete(0)
        assertEquals(midi.present[0].identity, midiChooser.state.chosen, "choosing a synthesizer leaves the MIDI destination as it was")
        assertEquals(0, midiEngine.closes)
        // Both are open at once: the same performance goes to each.
        assertNotNull(synthEngine.opened)
        assertNotNull(midiEngine.opened)

        synthChooser.choose(OdinPlugin.identity)
        assertEquals(midi.present[0].identity, OutputChoiceStore(keyValue).midiDestination()?.identity)
        midiChooser.choose(null)
        assertEquals(OdinPlugin.identity, OutputChoiceStore(keyValue).synth().identity)
    }

    @Test
    fun aStoredChoiceWrittenUnderAnotherRuleIsRefusedAndWrittenAnew() {
        // No format mark, or another one: nothing in it is read.
        val keyValue = KeyValueFake(mutableMapOf("synth" to DexedPlugin.identity, "midi" to "midi:x"))
        val store = OutputChoiceStore(keyValue)
        assertEquals(StoredSynth(MeloPrestoSingerId, "MeloPresto Singer", -1), store.synth())
        assertNull(store.midiDestination())
        assertEquals(mapOf("format" to OutputChoiceStore.Format), keyValue.values, "the old values are gone")
        val other = KeyValueFake(mutableMapOf("format" to "jammer-outputs/0", "synth.identity" to DexedPlugin.identity))
        assertEquals(MeloPrestoSingerId, OutputChoiceStore(other).synth().identity)
        // The rule in force before this one stored a synthesizer inside the app; values written under it are dropped too.
        assertEquals("jammer-outputs/4", OutputChoiceStore.Format)
        val former = KeyValueFake(mutableMapOf("format" to "jammer-outputs/2", "synth.identity" to "built-in", "synth.label" to "Built-in", "midi.identity" to "midi:x"))
        val restarted = OutputChoiceStore(former)
        assertEquals(StoredSynth(MeloPrestoSingerId, "MeloPresto Singer", -1), restarted.synth())
        assertNull(restarted.midiDestination())
        assertEquals(mapOf("format" to "jammer-outputs/4"), former.values)
    }
}
