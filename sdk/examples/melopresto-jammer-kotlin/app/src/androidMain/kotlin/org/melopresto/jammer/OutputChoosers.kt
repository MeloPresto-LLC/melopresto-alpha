// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

/**
 * The two choices a jammist makes about where a performance goes: the
 * synthesizer that plays it, and, separately, one MIDI destination that is
 * also sent it. The two are independent and may both receive the same
 * performance. These classes list, start and stop; they hold no selection
 * rule and no projection rule. Which mode a receiver is sent is decided in
 * Rust, by the session crate, and is only put into words here.
 */

/** Where the two choices are kept between runs: plain keys and values. */
internal interface OutputChoiceKeyValue {
    fun read(): Map<String, String>
    fun replace(values: Map<String, String>)
}

internal data class StoredSynth(val identity: String, val label: String, val presetIndex: Int)

internal data class StoredMidiDestination(val identity: String, val label: String)

/**
 * The stored choices. Each is stored by a stable identity, with the label it
 * had, so that a choice that can no longer be honoured can be named on the
 * screen. Values written under any other rule than [Format] are not read:
 * they are dropped and the choices start anew. A stored synthesizer whose
 * identity is not a plug-in's ([isPlugInIdentity]) is dropped alone, and the
 * synthesizer is MeloPresto Singer.
 */
internal class OutputChoiceStore(private val keyValue: OutputChoiceKeyValue) {
    private fun values(): Map<String, String> {
        val stored = keyValue.read()
        if (stored["format"] == Format) return stored
        return mapOf("format" to Format).also(keyValue::replace)
    }

    fun synth(): StoredSynth {
        val stored = values()
        val identity = stored["synth.identity"] ?: return SynthWithNoneStored
        if (!isPlugInIdentity(identity)) {
            // Not a plug-in's identity (the store was edited by hand, or damaged): it was never a choice of a
            // synthesizer, so it is dropped with its label and preset, and nothing of it is shown.
            keyValue.replace(stored.filterKeys { !it.startsWith("synth.") })
            return SynthWithNoneStored
        }
        return StoredSynth(identity, stored["synth.label"] ?: identity, stored["synth.preset"]?.toIntOrNull() ?: NoPreset)
    }

    fun saveSynth(synth: StoredSynth) {
        keyValue.replace(
            values() + mapOf("synth.identity" to synth.identity, "synth.label" to synth.label, "synth.preset" to synth.presetIndex.toString()),
        )
    }

    fun pendingSynthSetup(): String? = values()["synth.setup"]?.takeIf(::isPlugInIdentity)

    fun savePendingSynthSetup(identity: String?) {
        val others = values() - "synth.setup"
        keyValue.replace(if (identity == null) others else others + ("synth.setup" to identity))
    }

    fun midiDestination(): StoredMidiDestination? {
        val stored = values()
        val identity = stored["midi.identity"] ?: return null
        return StoredMidiDestination(identity, stored["midi.label"] ?: identity)
    }

    /** What the jammist stated about the receiver behind one destination, as the engine's `receiver` text; null when nothing is stated. */
    fun midiReceiver(identity: String): String? = values()[ReceiverPrefix + identity]

    /** Kept by the destination's identity, apart from the chosen destination, so that removing a destination clears nothing else. */
    fun saveMidiReceiver(identity: String, receiver: String?) {
        val others = values() - (ReceiverPrefix + identity)
        keyValue.replace(if (receiver == null) others else others + (ReceiverPrefix + identity to receiver))
    }

    fun saveMidiDestination(destination: StoredMidiDestination?) {
        val others = values().filterKeys { !it.startsWith("midi.") }
        keyValue.replace(
            if (destination == null) others else others + mapOf("midi.identity" to destination.identity, "midi.label" to destination.label),
        )
    }

    companion object {
        /**
         * The rule the values are written under; values written under any
         * other are dropped. Rule 4: each MIDI route is one of the
         * destination-specific choices, and with none stored the engine
         * chooses the strongest confirmed route.
         */
        const val Format = "jammer-outputs/4"
        private const val ReceiverPrefix = "receiver."
        /** The sound a plug-in loads by itself. */
        const val NoPreset = -1
        const val MeloPrestoSynthLabel = "MeloPresto Synth"
        /**
         * MeloPresto Synth: an AAP plug-in that ships inside MeloPresto
         * Jammer's own package (module `synth-plugin`), by the identity
         * [HostedSynthPlugin] gives it, `aap:<package>/<plug-in id>`.
         */
        const val MeloPrestoSynthIdentity = "aap:${BuildConfig.APPLICATION_ID}/urn:org.melopresto/synth"
        const val MeloPrestoSingerLabel = "MeloPresto Singer"
        /**
         * MeloPresto Singer: the second plug-in of the same library and the
         * same service, which sings each note on the solfa name of its
         * note-class.
         */
        const val MeloPrestoSingerIdentity = "aap:${BuildConfig.APPLICATION_ID}/urn:org.melopresto/singer"
        /**
         * The synthesizer chosen until the jammist chooses another, and the
         * one a third-party synthesizer that cannot play gives way to:
         * MeloPresto Singer.
         */
        val SynthWithNoneStored = StoredSynth(MeloPrestoSingerIdentity, MeloPrestoSingerLabel, NoPreset)
        /**
         * The synthesizers in MeloPresto Jammer's own package, in the order
         * the menu lists them. Both run in the one process `:synth`: when one
         * of them cannot start, the other cannot either, so neither gives way
         * to the other.
         */
        val OwnSynthIdentities = listOf(MeloPrestoSingerIdentity, MeloPrestoSynthIdentity)

        private val PlugInIdentity = Regex("aap:[A-Za-z0-9_.]+/\\S+")

        /**
         * Whether [identity] has the form [HostedSynthPlugin] gives a plug-in,
         * `aap:<package>/<plug-in id>`. Only such an identity is a stored
         * choice of a synthesizer.
         */
        fun isPlugInIdentity(identity: String): Boolean = PlugInIdentity.matches(identity)
    }
}

/** Finds installed AAP synthesizers and starts one. Android and the AAP host library are behind it. */
internal interface HostedSynthConnector {
    /** Every installed AAP synthesizer, in the host library's order. */
    fun plugins(): List<HostedSynthPlugin>

    /**
     * Binds to the plug-in's app and starts one instance, away from the
     * caller's thread. [result] is called on the caller's thread. A negative
     * [presetIndex] leaves the sound the plug-in loads.
     */
    fun open(plugin: HostedSynthPlugin, presetIndex: Int, result: (Result<HostedSynthInstance>) -> Unit)

    /** A new place to play one instance's audio. */
    fun audioSink(): HostedAudioSink

    /** Why no AAP synthesizer can be started on this device (the host library could not be loaded); null when one can. */
    fun unavailable(): String? = null
}

/**
 * How long a start of a synthesizer may take, from the request to the
 * connector to its answer: the bind to the plug-in's app and every call into
 * it up to the one that starts the instance. 30 seconds is the bound the
 * bind alone had; a start that works takes well under a second for
 * MeloPresto Singer and MeloPresto Synth and a few seconds for a third-party synthesizer whose app
 * must first be started. Past it the start is taken as one that could not
 * be made; see [JammerSynthChooser.startDeadlinePassed].
 */
internal const val StartDeadlineSeconds = 30

/**
 * How long a notice of what happened must have been on the screen, without a
 * break and with the app in the foreground, before leaving the app clears
 * it: long enough to read two sentences.
 */
internal const val NoticeReadMillis = 5_000L

/** A start that did not answer within its deadline. */
internal class HostedStartTookTooLong(seconds: Int) : IllegalStateException("it did not answer within $seconds seconds")

internal data class SynthOption(val identity: String, val label: String)

/** What the synthesizer chooser shows. */
internal data class SynthChooserState(
    val options: List<SynthOption>,
    val chosen: String,
    /** The chosen synthesizer's name, as the jammist sees it. */
    val chosenName: String,
    /** What plays now, in plain words. */
    val status: String,
    /**
     * What the jammist must be told beside the status: what holds the sound
     * up now (none can sound, the sound output is not ready, the synthesizer
     * is being started again, another app has the sound), or else what
     * happened since the jammist's last act (a change of synthesizer, a
     * start by itself, held notes ended).
     */
    val notice: String?,
    /** The chosen plug-in's own presets, once it plays. */
    val presetNames: List<String>,
    val presetIndex: Int,
    /**
     * No synthesizer sounds, none is starting, and the jammist may start the
     * chosen one again: the menu shows "Retry", and [notice] says that none
     * can sound and names "Retry". Never while a synthesizer plays.
     */
    val canRetry: Boolean = false,
    val setup: HostedSynthPlugin? = null,
    /** The selected synthesizer has not yet supplied its preset list. */
    val presetsLoading: Boolean = false,
)

/**
 * The synthesizer chooser: MeloPresto Singer, MeloPresto Synth and each other installed AAP
 * (Audio Plugins For Android) synthesizer. MeloPresto Jammer makes no
 * synthesizer's sound itself: a note sounds in the chosen synthesizer, which
 * runs in another process. Until it plays, and whenever none can, the
 * button-field still plays and is silent; every note is still recorded and
 * sent to a chosen MIDI destination.
 *
 * The states, each said on the screen:
 * - the chosen synthesizer plays;
 * - it is starting, or the sound output has not started: notes are silent
 *   until it is ready;
 * - a chosen third-party synthesizer is not installed, stopped or could not
 *   be started: MeloPresto Singer is chosen in its place, and the notice says
 *   which happened;
 * - no synthesizer can sound (MeloPresto Singer or MeloPresto Synth stopped and will not start,
 *   this device cannot run it, or the sound output could not be opened): one
 *   notice says so and why, and "Retry" starts the chosen one again. Nothing
 *   is tried again by itself, except MeloPresto Singer or MeloPresto Synth once after each act of
 *   the jammist (a choice, "Retry", a return to the app), when its process
 *   stops while it plays or it fails to start; the notice tells it. A start
 *   that has not answered within [StartDeadlineSeconds] is a start that
 *   failed, so a plug-in app that is alive and stuck cannot leave the
 *   chooser starting for ever;
 * - the output stream was opened again at another rate: the same
 *   synthesizer is opened again, and notes are silent until it is ready.
 *
 * The notice and "Retry" are read from the state each time they are shown
 * ([notice], [cannotSoundNow]); no path sets a notice that another must
 * remember to clear. While a synthesizer plays, is starting or waits for the
 * sound output, no notice can say that none can sound.
 *
 * Every method is called on one thread (the main thread).
 */
internal class JammerSynthChooser(
    private val engine: HostedSynthEngine,
    private val connector: HostedSynthConnector,
    private val store: OutputChoiceStore,
    private val profilesJson: () -> String,
    /** Ends every held note in the engine, and so in every open output. */
    private val allOff: () -> Unit,
    /** Starts playing a connected output; the second argument is this chooser's [generation] at that moment. */
    private val startOutput: (AapHostedSynthOutput, Int) -> Unit,
    private val blockFrames: Int = 256,
    private val changed: () -> Unit = {},
    /**
     * Called first in the one place an instance is closed, before it is: the
     * synthesizer's own screen, which belongs to that instance, is closed here.
     */
    private val instanceClosing: () -> Unit = {},
    /** How many times the engine has ended a hosted synthesizer's held notes because it fell behind. */
    private val heldNotesEnded: () -> Long = { 0L },
    /**
     * Called each time a start is asked of the connector, with this chooser's
     * [generation] then. The caller calls [startDeadlinePassed] with it
     * [StartDeadlineSeconds] later, on this thread.
     */
    private val startBegan: (Int) -> Unit = {},
    /**
     * Runs [work] away from the caller's thread. The instance of an abandoned
     * start is closed through it: closing calls into the plug-in app, which
     * was stuck for longer than a start's deadline and may still be slow, and
     * the caller's thread (the main thread) must not wait for it.
     */
    private val inBackground: (() -> Unit) -> Unit = { work -> Thread(work, "melo-hosted-synth-abandoned").apply { isDaemon = true }.start() },
    /** A monotonic clock, in milliseconds: how long a notice has been on the screen is measured on it. */
    private val nowMs: () -> Long = { System.nanoTime() / 1_000_000 },
) {
    private var plugins: List<HostedSynthPlugin> = emptyList()
    private var setupIdentity: String? = store.pendingSynthSetup()
    private var setup: HostedSynthPlugin? = null
        set(value) {
            field = value
            if (setupIdentity != value?.identity) {
                setupIdentity = value?.identity
                store.savePendingSynthSetup(setupIdentity)
            }
        }
    private var endedSeen = heldNotesEnded()
    private var chosen: StoredSynth = store.synth()
    private var output: AapHostedSynthOutput? = null
    private var playing: Pair<HostedSynthPlugin, HostedSynthSelection>? = null
    private var connecting: HostedSynthPlugin? = null
    private var presetNames: List<String> = emptyList()
    /**
     * What happened since the jammist's last act that is told while nothing
     * more pressing is: a start by itself that succeeded, or held notes
     * ended. An act of the jammist is a choice, "Retry", or leaving the app.
     */
    private var told: String? = null
    /** What happened to the third-party synthesizer MeloPresto Singer took the place of; told until the jammist's next act. */
    private var gaveWay: String? = null
    private var suspended = true
    private var focusHeld = true
    /** While the playing synthesizer is opened again after the stream's rate changed. */
    private var reopening = false
    /** Whether that opening has taken long enough to be said on the screen. */
    private var reopenTakesLong = false
    /** Why no synthesizer can sound, since the last start; it is shown through [cannotSoundNow] alone. */
    private var silent: String? = null
    /** What went before [silent] and leads its notice. */
    private var silentAfter: String? = null
    /** What happened to the synthesizer this one took the place of or is started again after; it leads the next notice that none can sound. */
    private var before: String? = null
    /** What happened to MeloPresto Singer or MeloPresto Synth, while it is being started again by itself. */
    private var restarting: StartByItself? = null
    /**
     * Since when each notice of what happened has been on the screen without
     * a break, in the foreground, on [nowMs]; null while it is not on the
     * screen (the app is away, or a more pressing notice is shown in its
     * place). Leaving the app clears a notice only once it has been on the
     * screen for [NoticeReadMillis]; see [suspend].
     */
    private var gaveWayOnScreenSince: Long? = null
    private var toldOnScreenSince: Long? = null
    /** How many times MeloPresto Singer or MeloPresto Synth may still be started again by itself: once after each act of the jammist. */
    private var restartsLeft = 1
    /** Whether the start by itself that was spent followed a stop of the chosen synthesizer's process while it played. */
    private var startedAgainAfterAStop = false

    /** One start of MeloPresto Singer or MeloPresto Synth by itself: [what] happened (a sentence), [toldAfter] is told once it plays, [afterAFailedStart] when a start had failed. */
    private class StartByItself(val what: String, val toldAfter: String, val afterAFailedStart: Boolean)

    /** Counts choices, so that the reply to an earlier one is known to be stale. */
    var generation = 0
        private set

    val muted: Boolean get() = !focusHeld

    val state: SynthChooserState
        get() = SynthChooserState(
            // MeloPresto Singer first, also when it cannot be listed (it is the choice with none stored, and Retry
            // starts it), then MeloPresto Synth, then each other installed synthesizer.
            options = OutputChoiceStore.OwnSynthIdentities.mapNotNull { own ->
                plugins.firstOrNull { it.identity == own }?.let { SynthOption(it.identity, it.label(plugins)) }
                    ?: SynthOption(own, OutputChoiceStore.MeloPrestoSingerLabel).takeIf { own == OutputChoiceStore.MeloPrestoSingerIdentity }
            } + plugins.filter { it.identity !in OutputChoiceStore.OwnSynthIdentities }.map { SynthOption(it.identity, it.label(plugins)) },
            chosen = chosen.identity,
            chosenName = chosen.label,
            status = status(),
            notice = notice(),
            presetNames = presetNames,
            presetIndex = chosen.presetIndex,
            canRetry = cannotSoundNow != null,
            setup = setup,
            presetsLoading = connecting != null || waitingForStream || reopening,
        )

    /**
     * Why no synthesizer can sound, exactly while none can and a start is
     * possible: none plays, none is starting, none waits for the sound
     * output, and the app is in the foreground, where "Retry" is. Both the
     * notice that none can sound and "Retry" are read from this, so neither
     * can be shown while a synthesizer plays, and neither without the other.
     */
    private val cannotSoundNow: String?
        get() = silent.takeIf { !suspended && playing == null && connecting == null && !waitingForStream }

    /** Tells the screen that the state changed, having first noted which notices of what happened are on it now. */
    private fun settled() {
        noteWhatIsOnScreen()
        changed()
    }

    /** Each notice of what happened is on the screen when the app is in the foreground and the notice shown holds it. */
    private fun noteWhatIsOnScreen() {
        val shown = if (suspended) null else notice()
        val now = nowMs()
        val wentTo = gaveWay?.let(HostedSynthNotice::wentToMeloPrestoSinger)
        gaveWayOnScreenSince = if (wentTo != null && shown?.contains(wentTo) == true) gaveWayOnScreenSince ?: now else null
        toldOnScreenSince = if (told != null && shown?.contains(told!!) == true) toldOnScreenSince ?: now else null
    }

    /** The notice, read from the state: what holds the sound up now, or else what happened since the jammist's last act. */
    private fun notice(): String? {
        cannotSoundNow?.let { return listOfNotNull(silentAfter, HostedSynthNotice.noSynthesizer(it, chosen.label)).joinToString(" ") }
        if (waitingForStream) return HostedSynthNotice.soundOutputNotReady(chosen.label)
        val wentTo = gaveWay?.let(HostedSynthNotice::wentToMeloPrestoSinger)
        connecting?.let { plugin ->
            restarting?.let { return listOfNotNull(wentTo, HostedSynthNotice.startingAgain(it.what)).joinToString(" ") }
            if (reopening && reopenTakesLong) return HostedSynthNotice.reopening(plugin.displayName)
        }
        if (playing != null && !focusHeld) return HostedSynthNotice.soundTaken(chosen.label)
        return listOfNotNull(wentTo, told).joinToString(" ").ifEmpty { null }
    }

    /** Whether the chosen synthesizer is one of MeloPresto Jammer's own package (MeloPresto Singer or MeloPresto Synth). */
    private val ownSynthChosen: Boolean get() = chosen.identity in OutputChoiceStore.OwnSynthIdentities

    /**
     * Reads again what is installed. A chosen third-party synthesizer that
     * is gone gives way to MeloPresto Singer, and the screen says so.
     */
    fun refresh() {
        plugins = connector.plugins()
        setup = setupIdentity?.let { requested -> plugins.firstOrNull { it.identity == requested } }
        if (!ownSynthChosen && plugins.none { it.identity == chosen.identity }) {
            goToMeloPrestoSinger(HostedSynthNotice.notInstalled(chosen.label))
        }
        settled()
    }

    /** The jammist's choice: one installed synthesizer, with one of its own presets or the sound it loads. */
    fun choose(identity: String, presetIndex: Int = OutputChoiceStore.NoPreset) {
        // Re-read at the user's act: Android may have disabled a service since the menu opened.
        plugins = connector.plugins()
        val plugin = plugins.firstOrNull { it.identity == identity }
        if (plugin != null && plugin.availability != SynthAvailability.Ready) {
            setup = plugin
            settled()
            return
        }
        setup = null
        byTheJammist()
        chosen = if (plugin == null) OutputChoiceStore.SynthWithNoneStored else StoredSynth(plugin.identity, plugin.displayName, presetIndex)
        store.saveSynth(chosen)
        suspended = false
        begin()
    }

    /** Cancelling setup leaves the playing and stored choices alone. */
    fun dismissSetup() {
        setup = null
        settled()
    }

    /** "Retry": the chosen synthesizer is started again, after what is installed is read again. */
    fun retry() {
        byTheJammist()
        suspended = false
        plugins = connector.plugins()
        begin()
    }

    /** An act of the jammist: what happened before it is no longer told, and one start by itself is allowed again. */
    private fun byTheJammist() {
        reopening = false
        told = null
        gaveWay = null
        gaveWayOnScreenSince = null
        toldOnScreenSince = null
        before = null
        restarting = null
        restartsLeft = 1
        startedAgainAfterAStop = false
    }

    /** The app is in the foreground: the stored choice plays again. */
    fun resume() {
        val wasSuspended = suspended
        plugins = connector.plugins()
        val requested = setupIdentity?.let { wanted -> plugins.firstOrNull { it.identity == wanted } }
        setup = requested
        if (requested?.availability == SynthAvailability.Ready) {
            choose(requested.identity)
            return
        }
        if (!wasSuspended) {
            settled()
            return
        }
        suspended = false
        restartsLeft = 1
        startedAgainAfterAStop = false
        begin()
    }

    /** The app leaves the foreground: every note is released and the plug-in instance is closed. The choice stands. */
    fun suspend() {
        if (suspended) return
        reopening = false
        restarting = null
        waitingForStream = false
        // Leaving the app is an act of the jammist: a notice that has been on the screen long enough to be read
        // is not told again on the return. One that has not (a call screen covered it a second after it came, or
        // a more pressing notice stood in its place) is kept and shown at the return, and so is what happens
        // while the app is away, because the jammist has not seen it.
        val now = nowMs()
        if (toldOnScreenSince?.let { now - it >= NoticeReadMillis } == true) told = null
        if (gaveWayOnScreenSince?.let { now - it >= NoticeReadMillis } == true) gaveWay = null
        if (gaveWay == null) before = null
        suspended = true
        generation += 1
        stopPlaying()
        settled()
    }

    /**
     * The plug-in's connection ended while it played; [atGeneration] is the
     * generation its output was started with. A third-party synthesizer
     * gives way to MeloPresto Singer. MeloPresto Singer or MeloPresto Synth (its process `:synth`
     * stopped) is started again by itself once, and the notice says so; if
     * it stops again, no synthesizer sounds until the jammist taps "Retry".
     */
    fun ended(atGeneration: Int) {
        if (atGeneration != generation || playing == null) return
        val label = chosen.label
        if (!ownSynthChosen) {
            goToMeloPrestoSinger(HostedSynthNotice.stopped(label))
        } else if (restartsLeft > 0) {
            before = HostedSynthNotice.stopped(label)
            startedAgainAfterAStop = true
            startByItself(StartByItself(HostedSynthNotice.stopped(label), HostedSynthNotice.startedAgain(label), afterAFailedStart = false))
        } else {
            cannotSound(if (startedAgainAfterAStop) HostedSynthNotice.stoppedAgain(label) else HostedSynthNotice.stoppedWhy(label))
        }
        settled()
    }

    /** The one start of MeloPresto Singer or MeloPresto Synth by itself that each act of the jammist allows; the caller has seen that one is left. */
    private fun startByItself(start: StartByItself) {
        restartsLeft -= 1
        restarting = start
        told = null
        begin()
    }

    /**
     * The output stream was opened again at another rate than the playing
     * synthesizer's; [atGeneration] is the generation its output was started
     * with. The same choice is opened again, at the stream's rate, so that
     * nothing is played at the wrong speed and pitch. Until it plays again,
     * notes are silent.
     */
    fun rateChanged(atGeneration: Int) {
        if (atGeneration != generation || playing == null) return
        reopening = true
        reopenTakesLong = false
        // What is installed is read again: the app may have gone since the list was last read.
        plugins = connector.plugins()
        begin()
    }

    /** Called a moment after [rateChanged]: if the synthesizer is still being opened again, the screen says so. */
    fun reopenTakingLong(atGeneration: Int) {
        if (atGeneration != generation || !reopening || connecting == null) return
        reopenTakesLong = true
        settled()
    }

    /**
     * [StartDeadlineSeconds] have passed since the start of generation
     * [atGeneration] was asked for. If that start is still under way it has
     * not answered: the plug-in's process is alive and stuck in one of the
     * calls of a start (a dead process fails them at once). The start is
     * abandoned and taken as one that could not be made: a third-party
     * synthesizer gives way to MeloPresto Singer; MeloPresto Singer or MeloPresto Synth is given
     * its one start by itself, or none can sound and "Retry" is offered. The
     * abandoned start's answer, if one ever comes, is for an earlier
     * generation: [connected] closes its instance and changes nothing.
     */
    fun startDeadlinePassed(atGeneration: Int) {
        val plugin = connecting ?: return
        if (atGeneration != generation) return
        generation += 1
        connecting = null
        couldNotStart(plugin, HostedStartTookTooLong(StartDeadlineSeconds))
        settled()
    }

    /** Whether the chosen synthesizer waits for the sound output to start; see [streamReady]. */
    var waitingForStream = false
        private set

    /** The sound output has started: a synthesizer that waited for it is started now. */
    fun streamReady() {
        if (!waitingForStream) return
        waitingForStream = false
        if (!suspended) begin()
    }

    /**
     * The sound output could not be opened. No synthesizer can sound without
     * it: the choice stands, the notice says so, and "Retry" tries again.
     */
    fun soundOutputFailed() {
        waitingForStream = false
        cannotSound(HostedSynthNotice.NoSoundOutput)
        settled()
    }

    /** Android reports a change of the audio focus ([change], an `AudioManager.AUDIOFOCUS_*` code); [hostedFocusAfter] says what it does. */
    fun audioFocusChanged(change: Int) {
        when (hostedFocusAfter(change)) {
            HostedFocus.Held -> audioFocus(held = true)
            HostedFocus.NotHeld -> audioFocus(held = false)
            HostedFocus.NoChange -> Unit
        }
    }

    /** Whether MeloPresto Jammer holds the audio focus. Without it the hosted synthesizer is silent and its notes are ended. */
    fun audioFocus(held: Boolean) {
        if (held == focusHeld) return
        focusHeld = held
        output?.muted = !held
        if (!held) allOff()
        settled()
    }

    /**
     * Looks whether the engine ended the hosted synthesizer's held notes
     * since the last look, because it fell behind; if so the notice says so,
     * once for each time. Returns whether the notice changed.
     */
    fun lookForEndedNotes(): Boolean {
        val now = heldNotesEnded()
        if (now <= endedSeen) return false
        endedSeen = now
        val (plugin, _) = playing ?: return false
        told = HostedSynthNotice.fellBehind(plugin.displayName)
        toldOnScreenSince = null
        noteWhatIsOnScreen()
        return true
    }

    private fun begin() {
        generation += 1
        stopPlaying()
        // A start: whatever said that none can sound, or that one waits for the sound output, is over.
        silent = null
        silentAfter = null
        waitingForStream = false
        val plugin = plugins.firstOrNull { it.identity == chosen.identity }
        if (plugin == null) {
            if (ownSynthChosen) {
                cannotSound(
                    connector.unavailable()?.let { HostedSynthNotice.deviceCannotRunIt(chosen.label, it) } ?: HostedSynthNotice.notInThisCopy(chosen.label),
                    stopped = true,
                )
            } else {
                goToMeloPrestoSinger(HostedSynthNotice.notInstalled(chosen.label))
            }
            settled()
            return
        }
        if (plugin.availability != SynthAvailability.Ready) {
            setup = plugin
            if (ownSynthChosen) cannotSound("${plugin.displayName} is disabled in phone settings", stopped = true)
            else goToMeloPrestoSinger("${plugin.displayName} is sleeping or disabled in phone settings.")
            settled()
            return
        }
        val expected = generation
        connecting = plugin
        startBegan(expected)
        connector.open(plugin, chosen.presetIndex) { result -> connected(expected, plugin, result) }
        settled()
    }

    private fun connected(expected: Int, plugin: HostedSynthPlugin, result: Result<HostedSynthInstance>) {
        if (expected != generation) {
            // Another choice was made while this one was still connecting.
            // Closed away from this thread: closing calls into the plug-in app. This instance never played, so it
            // has no screen and no audio of its own to close first.
            result.getOrNull()?.let { late -> inBackground { runCatching { late.close() } } }
            return
        }
        connecting = null
        val instance = result.getOrElse { error ->
            if (error is HostedStreamNotReady) {
                // Not the synthesizer failing: the choice stands, and it starts when the sound output does.
                reopening = false
                waitingForStream = true
                settled()
                return
            }
            couldNotStart(plugin, error)
            settled()
            return
        }
        val next = AapHostedSynthOutput(engine, blockFrames)
        var handedToOutput = false
        val selection = try {
            // A touch still held must sound nothing in the new synthesizer.
            allOff()
            val profiles = profilesJson()
            val sink = connector.audioSink()
            handedToOutput = true
            // From here the output closes the instance and the sink itself if it cannot connect.
            next.connect(plugin, profiles, instance, sink)
        } catch (error: Exception) {
            if (!handedToOutput) runCatching { instance.close() }
            couldNotStart(plugin, error)
            settled()
            return
        }
        next.muted = !focusHeld
        reopening = false
        restarting?.let { told = it.toldAfter; toldOnScreenSince = null }
        restarting = null
        // What went before is told by the notice that stands; it leads no later one.
        before = null
        output = next
        playing = plugin to selection
        presetNames = instance.presetNames
        startOutput(next, generation)
        settled()
    }

    private fun stopPlaying() {
        instanceClosing()
        allOff()
        connecting = null
        playing = null
        presetNames = emptyList()
        output?.close()
        output = null
    }

    /**
     * A synthesizer that could not be started. A third-party one gives way to
     * MeloPresto Singer. MeloPresto Singer or MeloPresto Synth (its process may have stopped while
     * it was connecting) is started once more by itself, if the jammist's
     * last act still allows a start by itself and this device can run it;
     * otherwise none can sound. A start by itself that fails starts nothing
     * more, so no loop can form.
     */
    private fun couldNotStart(plugin: HostedSynthPlugin, error: Throwable) {
        val name = plugin.displayName
        if (!ownSynthChosen) {
            goToMeloPrestoSinger(HostedSynthNotice.couldNotStart(name, error))
        } else if (restartsLeft > 0 && connector.unavailable() == null) {
            startedAgainAfterAStop = false
            startByItself(StartByItself(HostedSynthNotice.couldNotStart(name, error), HostedSynthNotice.startedAfterAFailedStart(name, error), afterAFailedStart = true))
        } else if (restarting?.afterAFailedStart == true) {
            cannotSound(HostedSynthNotice.couldNotStartTwiceWhy(name, error))
        } else {
            cannotSound(HostedSynthNotice.couldNotStartWhy(name, error))
        }
    }

    /** The chosen third-party synthesizer cannot play ([what] says which happened): MeloPresto Singer is chosen and started in its place. */
    private fun goToMeloPrestoSinger(what: String) {
        reopening = false
        restarting = null
        chosen = OutputChoiceStore.SynthWithNoneStored
        store.saveSynth(chosen)
        before = what
        gaveWay = what
        gaveWayOnScreenSince = null
        told = null
        if (suspended) {
            generation += 1
            stopPlaying()
        } else {
            // Stops what played, then starts MeloPresto Singer.
            begin()
        }
    }

    /**
     * No synthesizer can sound, because of [why]. The button-field stays
     * playable and silent; nothing is tried again until the jammist taps
     * "Retry". [stopped] when the caller has already stopped what played.
     */
    private fun cannotSound(why: String, stopped: Boolean = false) {
        reopening = false
        restarting = null
        waitingForStream = false
        if (!stopped) {
            generation += 1
            stopPlaying()
        }
        silent = why
        silentAfter = before
        before = null
        // What happened before is said by this notice; a start by itself or ended notes are told no longer.
        told = null
    }

    private fun status(): String {
        connecting?.let {
            return if (reopening) "Opening ${it.displayName} again at the output's new rate. Notes are silent until it is ready."
            else "Starting ${it.displayName}. Notes are silent until it is ready."
        }
        if (waitingForStream) return "The sound output has not started. ${chosen.label} starts when it does; notes are silent until then."
        val (plugin, selection) = playing ?: return HostedSynthNotice.NoSynthesizerPlays
        val name = plugin.displayName
        return when (selection.route) {
            RouteMpe -> "$name plays. Each note is sent its own pitch, as this build was measured to follow${selection.profileWords()}."
            RouteKeyNumbers ->
                "$name plays. It is sent key numbers alone, because " +
                    (if (selection.profile == null) "this build has not been measured" else "this build was measured to have no way to be sent each note's pitch${selection.profileWords()}") +
                    ". Every note sounds at the nearest key of 12-edo (the octave in 12 equal steps)."
            RouteMeloPrestoSupport ->
                "$name plays. It is sent each note's lattice position, the tuning and the motion values (MeloPresto Support)${selection.profileWords()}."
            else -> "$name plays (${selection.mode}: ${selection.reason})."
        }
    }
}

/** Every notice the synthesizer chooser gives about a hosted synthesizer, worded in one place. */
internal object HostedSynthNotice {
    /** The status while no synthesizer plays and none is starting. */
    const val NoSynthesizerPlays = "No synthesizer plays. Notes are silent; each is still recorded and sent to a chosen MIDI destination."

    fun notInstalled(label: String) = "$label is no longer installed."
    fun stopped(label: String) = "$label stopped."
    fun couldNotStart(label: String, error: Throwable) = "$label could not be started (${reason(error)})."
    fun wentToMeloPrestoSinger(what: String) = "$what MeloPresto Jammer went to ${OutputChoiceStore.MeloPrestoSingerLabel}."
    /** [what] happened to MeloPresto Singer or MeloPresto Synth (a sentence: it stopped, or it could not be started), and it is being started again by itself. */
    fun startingAgain(what: String) = "$what MeloPresto Jammer is starting it again; notes are silent until it is ready."
    fun startedAgain(label: String) = "$label stopped, and MeloPresto Jammer started it again."
    fun startedAfterAFailedStart(label: String, error: Throwable) = "$label could not be started at first (${reason(error)}), and MeloPresto Jammer started it again."

    /** One notice for every case in which no synthesizer can sound: [why] it cannot, what still works, and the one control that starts [label] again. */
    fun noSynthesizer(why: String, label: String) =
        "No synthesizer can sound: $why. The button-field still plays, in silence: every note is recorded and sent to a chosen MIDI destination. Tap Retry to start $label again."

    // The reasons [noSynthesizer] is given, each a clause without its full stop.
    fun stoppedAgain(label: String) = "$label stopped again"
    fun stoppedWhy(label: String) = "$label stopped"
    fun couldNotStartWhy(label: String, error: Throwable) = "$label could not be started (${reason(error)})"
    fun couldNotStartTwiceWhy(label: String, error: Throwable) = "$label could not be started, also at a second try (${reason(error)})"
    fun deviceCannotRunIt(label: String, reason: String) = "this device cannot run $label ($reason)"
    fun notInThisCopy(label: String) = "$label was not found in this copy of MeloPresto Jammer"
    const val NoSoundOutput = "the sound output could not be opened"

    fun soundTaken(label: String) = "Another app has taken the sound. $label is silent until it gives the sound back."
    fun reopening(label: String) = "$label is being opened again at the output's new rate; notes are silent until it is ready."
    fun soundOutputNotReady(label: String) = "The sound output is not ready yet. $label will start when it is."
    fun fellBehind(label: String) = "$label fell behind, so MeloPresto Jammer ended the notes it was holding. Play them again."

    private fun reason(error: Throwable) = error.message ?: error.javaClass.simpleName
}

/** The engine's words for the route the shared selection chose; they are put into words for the jammist here, never decided here. */
private const val RouteMpe = "mpe"
private const val RouteMidi2AbsolutePitch = "midi2_absolute_pitch"
private const val RouteKeyNumbers = "key_number_only"
private const val RouteMeloPrestoSupport = "melopresto_support"

private fun HostedSynthSelection.profileWords(): String = profile?.let { " (profile $it)" }.orEmpty()

/**
 * A plug-in's line on the menu: its name and its package's version. Two installed plug-ins of one
 * name and version (MeloPresto Synth in MeloPresto Jammer's package beside another package's) would
 * read the same, so each of them also names its package.
 */
private fun HostedSynthPlugin.label(all: List<HostedSynthPlugin> = emptyList()): String {
    val base = "$displayName, version $versionName ($versionCode)"
    val alike = all.count { it.displayName == displayName && it.versionName == versionName && it.versionCode == versionCode }
    val label = if (alike > 1) "$base, from $packageName" else base
    return label + when (availability) {
        SynthAvailability.Ready -> ""
        SynthAvailability.Sleeping -> " — Sleeping; setup needed"
        SynthAvailability.Disabled -> " — Disabled; setup needed"
    }
}

/** One writable port of one MIDI device. */
internal data class MidiPortDestination(
    /** What a choice of this port is stored by. */
    val identity: String,
    val deviceName: String,
    val portNumber: Int,
    val portName: String,
    val target: MidiPortTarget,
) {
    /** The device's name, the port's number and name, and the port's transport: a device may offer the same port number on each. */
    val label: String = "$deviceName, port $portNumber" + (if (portName.isBlank()) "" else " ($portName)") + ", " +
        when (target.transport) {
            "MIDI1_BYTES" -> "MIDI 1.0"
            "UMP" -> "MIDI 2.0 (UMP, Universal MIDI Packets)"
            else -> target.transport
        }
}

/** Lists MIDI destinations and opens one. The Android MIDI service is behind it. */
internal interface MidiDestinationConnector {
    fun destinations(): List<MidiPortDestination>

    /** Opens the port; [result] is called on the caller's thread. */
    fun open(destination: MidiPortDestination, result: (Result<RealtimePacketSink>) -> Unit)
}

/** [identity] is null for "None". */
internal data class MidiDestinationOption(val identity: String?, val label: String)

/** One route the selected destination can carry; [receiver] is the engine's stored statement. */
internal data class MidiRouteOption(
    val receiver: String,
    val label: String,
    val recommended: Boolean = false,
    val profileId: String? = null,
    val synthName: String? = null,
)

internal data class MidiReceivingSynthOption(val profileId: String?, val label: String)

internal data class MidiDestinationChooserState(
    val options: List<MidiDestinationOption>,
    val chosen: String?,
    val status: String,
    val notice: String?,
    /** The routes for the selected destination; empty while none is chosen. */
    val routes: List<MidiRouteOption>,
    val receivingSynths: List<MidiReceivingSynthOption>,
    val receivingSynthSelected: String?,
    /** The entry in effect for the open port, as the engine states it; null while none is open. */
    val receiverInEffect: String?,
    /** The stored route, or the engine's highest supported route by default. */
    val routeSelected: String?,
)

/**
 * The MIDI destination chooser: "None" and each writable port of each MIDI
 * device. It is apart from the synthesizer chooser; a chosen destination is
 * sent the performance whichever synthesizer plays. Every method is called
 * on one thread (the main thread).
 */
internal class JammerMidiDestinationChooser(
    private val engine: MidiPortEngine,
    private val connector: MidiDestinationConnector,
    private val store: OutputChoiceStore,
    private val profilesJson: () -> String,
    /**
     * Starts sending a connected output's packets as the notes are played.
     * The second argument is to be called, on this chooser's thread, if a
     * send to the destination fails.
     */
    private val startOutput: (JammerMidiPortOutput, () -> Unit) -> Unit,
    private val changed: () -> Unit = {},
) {
    private var destinations: List<MidiPortDestination> = emptyList()
    private var chosen: StoredMidiDestination? = store.midiDestination()
    private var output: JammerMidiPortOutput? = null
    private var sending: Pair<MidiPortDestination, MidiPortSelection>? = null
    private var opening: MidiPortDestination? = null
    private var notice: String? = null
    private var suspended = true
    private var generation = 0
    private var routes: List<MidiRouteOption> = emptyList()

    /** Reads routes for the chosen port after its transport and name are known. */
    private fun readRoutes() {
        val destination = destinations.firstOrNull { it.identity == chosen?.identity }
        if (destination == null) { routes = emptyList(); return }
        routes = try {
            val target = destination.target
            val listed = org.json.JSONArray(engine.routesJson(target.name, target.version, target.route, target.transport, profilesJson()))
            (0 until listed.length()).map { index ->
                val entry = listed.getJSONObject(index)
                MidiRouteOption(
                    entry.getString("receiver"), entry.getString("label"), entry.optBoolean("recommended", false),
                    if (entry.isNull("profile")) null else entry.getString("profile"),
                    if (entry.isNull("synth")) null else entry.getString("synth"),
                )
            }
        } catch (error: Exception) {
            notice = "The routes for ${destination.label} cannot be listed (${error.message ?: error.javaClass.simpleName})."
            emptyList()
        }
    }

    val state: MidiDestinationChooserState
        get() {
            val selected = sending?.second?.receiverStated ?: chosen?.let { store.midiReceiver(it.identity) }
                ?: routes.firstOrNull { it.recommended }?.receiver
            val profile = routes.firstOrNull { it.receiver == selected }?.profileId
            val synths = if (chosen == null) emptyList() else
                (if (routes.any { it.profileId == null }) listOf(MidiReceivingSynthOption(null, "Unidentified receiver")) else emptyList()) +
                    routes.filter { it.profileId != null }.distinctBy { it.profileId }
                        .map { MidiReceivingSynthOption(it.profileId, it.synthName ?: it.profileId!!) }
            return MidiDestinationChooserState(
                options = listOf(MidiDestinationOption(null, "None")) + destinations.map { MidiDestinationOption(it.identity, it.label) },
                chosen = chosen?.identity,
                status = status(),
                notice = notice,
                routes = routes.filter { it.profileId == profile },
                receivingSynths = synths,
                receivingSynthSelected = profile,
                receiverInEffect = sending?.second?.receiverInEffect,
                routeSelected = selected,
            )
        }

    /** Identifies the synthesizer behind an otherwise unnamed MIDI port and chooses its strongest route. */
    fun chooseReceivingSynth(profileId: String?) {
        val strongest = routes.firstOrNull { it.profileId == profileId && (profileId != null || it.recommended) }
            ?: routes.firstOrNull { it.profileId == profileId }
            ?: return
        chooseRoute(strongest.receiver)
    }

    /** Reads again which ports are present. A chosen destination that is gone leaves none chosen, and the screen says so. */
    fun refresh() {
        destinations = connector.destinations()
        val wanted = chosen
        if (wanted != null && destinations.none { it.identity == wanted.identity }) removed(wanted)
        readRoutes()
        changed()
    }

    /** The chosen destination has gone: none is chosen, never another one, and the screen says so. */
    private fun removed(wanted: StoredMidiDestination) {
        generation += 1
        stopSending()
        chosen = null
        store.saveMidiDestination(null)
        routes = emptyList()
        notice = "${wanted.label} was removed. No MIDI destination is chosen."
    }

    /** A send to the destination failed while it was sending; [atGeneration] is the generation its output was started with. */
    private fun lost(atGeneration: Int) {
        val wanted = chosen
        if (atGeneration != generation || sending == null || wanted == null) return
        removed(wanted)
        changed()
    }

    /** The jammist's choice: one port, or null for none. */
    fun choose(identity: String?) {
        notice = null
        // The destination that already plays, or is opening, is not opened again: an opening
        // closed while its receiver's setup is still being sent would leave that setup cut short.
        if (identity != null && !suspended && identity == chosen?.identity && (sending?.first?.identity == identity || opening?.identity == identity)) {
            changed()
            return
        }
        val destination = destinations.firstOrNull { it.identity == identity }
        chosen = destination?.let { StoredMidiDestination(it.identity, it.label) }
        store.saveMidiDestination(chosen)
        readRoutes()
        suspended = false
        begin()
    }

    fun resume() {
        if (!suspended) return
        suspended = false
        refresh()
        begin()
    }

    /**
     * The jammist's statement of the receiver behind the chosen destination,
     * as one listed entry's `receiver` text. It is stored with the
     * destination, and the port is opened again with it, after every held
     * note is released, as a change of destination does.
     */
    fun chooseRoute(receiver: String) {
        val destination = chosen ?: return
        if (routes.none { it.receiver == receiver }) return
        notice = null
        val stored = store.midiReceiver(destination.identity) == receiver
        store.saveMidiReceiver(destination.identity, receiver)
        // The entry the destination already plays with, or is opening with, opens nothing again.
        val playingIt = sending?.let { (port, selection) -> port.identity == destination.identity && selection.receiverStated == receiver } == true
        if (!suspended && (playingIt || (stored && opening?.identity == destination.identity))) {
            changed()
            return
        }
        suspended = false
        begin()
    }

    /** The app leaves the foreground: every note is released at the destination and the port is closed. The choice stands. */
    fun suspend() {
        if (suspended) return
        suspended = true
        generation += 1
        stopSending()
        changed()
    }

    private fun begin() {
        generation += 1
        stopSending()
        val destination = destinations.firstOrNull { it.identity == chosen?.identity }
        if (destination != null) {
            val expected = generation
            opening = destination
            connector.open(destination) { result -> opened(expected, destination, result) }
        }
        changed()
    }

    private fun opened(expected: Int, destination: MidiPortDestination, result: Result<RealtimePacketSink>) {
        if (expected != generation) {
            // Another choice was made while this port was still opening.
            result.getOrNull()?.close()
            return
        }
        opening = null
        val next = JammerMidiPortOutput(engine)
        val selection = try {
            next.connect(destination.target, profilesJson(), store.midiReceiver(destination.identity).orEmpty(), result.getOrThrow())
        } catch (error: Exception) {
            if (destination.target.transport == "UMP" && result.isSuccess) {
                // An open Android UMP port does not confirm the receiver's protocol.
                // Keep its chooser reachable when the adapter needs that confirmation.
                notice = "${destination.label} is not sending (${error.message ?: error.javaClass.simpleName}). Choose a Route, or select the destination again to retry."
            } else {
                chosen = null
                store.saveMidiDestination(null)
                notice = "${destination.label} could not be opened (${error.message ?: error.javaClass.simpleName}). No MIDI destination is chosen."
            }
            changed()
            return
        }
        output = next
        sending = destination to selection
        selection.storedReceiverNotUsed?.let {
            notice = "The receiver stored for ${destination.label} was not used ($it). The destination's name decided the receiver."
        }
        val startedAt = generation
        startOutput(next) { lost(startedAt) }
        changed()
    }

    private fun stopSending() {
        opening = null
        sending = null
        output?.close()
        output = null
    }

    private fun status(): String {
        opening?.let { return "Opening ${it.label}." }
        val (destination, selection) = sending ?: return chosen?.let { "${it.label} is selected but is not sending." }
            ?: "No MIDI destination is chosen."
        val profile = selection.profile?.let { " (profile $it)" }.orEmpty()
        val sent = when (selection.route) {
            RouteMpe -> "${destination.label} is sent each note with its own pitch$profile."
            RouteMidi2AbsolutePitch -> "${destination.label} is sent each note with its own MIDI 2.0 pitch$profile. Performer controls are sent as channel controls for mapping in the synthesizer."
            RouteKeyNumbers ->
                "${destination.label} is sent key numbers alone$profile. There every note sounds at the nearest key of 12-edo (the octave in 12 equal steps)."
            else -> "${destination.label} is sent the notes (${selection.mode})."
        }
        val receiverName = when {
            selection.profile == null && selection.route == RouteKeyNumbers -> "Key numbers alone"
            else -> routes.firstOrNull { it.receiver == selection.receiverInEffect }?.synthName
                ?: routes.firstOrNull { it.receiver == selection.receiverInEffect }?.label
                ?: routes.firstOrNull { it.profileId == selection.profile }?.synthName
        }
        val inEffect = receiverName?.let { ": $it" }.orEmpty()
        val decided = if (selection.decidedByPortName) " The destination's name decided the receiver$inEffect." else ""
        return "$sent$decided Reason: ${selection.reason}."
    }
}
