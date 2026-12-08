// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.midi.MidiDeviceInfo
import android.media.midi.MidiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.melopresto.jammer.aaphost.AapHost

private const val OutputsLogTag = "JammerOutputs"

/**
 * The blocks the hosted synthesizer is run in: 128 frames (2.7 ms at 48 kHz).
 * A note is rendered into the next block, so the block is kept short. The
 * rate is the output stream's own, read when the plug-in is opened.
 */
private const val HostedBlockFrames = 128

/** How long opening the playing synthesizer again may take before the screen says that notes are silent meanwhile. */
private const val ReopenNoticeMillis = 500L

/** How often a synthesizer waiting for the sound output to start asks whether it has. */
private const val StreamWatchMillis = 250L

/**
 * The Android side of the two output choices: it owns the lifecycle and the
 * audio plumbing of the hosted synthesizer and of the MIDI destination, and
 * keeps what the two choosers show. Created and used on the main thread.
 */
internal class JammerOutputs(
    private val context: Context,
    private val audioEngine: JammerAudioEngine,
    captureIntent: Intent?,
) : AutoCloseable {
    private val main = Handler(Looper.getMainLooper())
    private val profiles: String by lazy { receiverProfilesJson(context) }
    private val store = OutputChoiceStore(SharedPreferencesKeyValue(context))
    private val audioManager = context.getSystemService(AudioManager::class.java)
    private val midiManager = context.getSystemService(MidiManager::class.java)
    private val synthConnector = AapSynthConnector(context, main, captureIntent, audioEngine.hostedAudio)
    private var closed = false

    private val focusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(hostedAudioAttributes())
        .setOnAudioFocusChangeListener({ change ->
            Log.i(OutputsLogTag, "audio focus change $change")
            synths.audioFocusChanged(change)
        }, main)
        .build()

    private val synths: JammerSynthChooser = JammerSynthChooser(
        engine = audioEngine.hostedSynth,
        connector = synthConnector,
        store = store,
        profilesJson = { profiles },
        allOff = audioEngine::allOff,
        // A start that has not answered by then is abandoned: its thread stays in the call into the plug-in app
        // until that call returns or the app's process dies, and its late answer is then closed by the chooser.
        startBegan = { generation -> main.postDelayed({ if (!closed) synths.startDeadlinePassed(generation) }, StartDeadlineSeconds * 1000L) },
        startOutput = { output, generation ->
            val granted = audioManager?.requestAudioFocus(focusRequest) != AudioManager.AUDIOFOCUS_REQUEST_FAILED
            synths.audioFocus(held = granted)
            synthConnector.lastOpened?.let { synthScreen.started(SynthScreenAddress(generation, it.packageName(), it.pluginId(), it.instanceId())) }
            synthScreenAddress = synthScreen.address
            output.start(
                raisePriority = { runCatching { android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO) } },
                ended = { main.post { if (!closed) synths.ended(generation) } },
                restart = {
                    main.post {
                        if (closed) return@post
                        synths.rateChanged(generation)
                        val reopening = synths.generation
                        // Said on the screen only if the reopen takes long enough to notice.
                        main.postDelayed({ if (!closed) synths.reopenTakingLong(reopening) }, ReopenNoticeMillis)
                    }
                },
            )
        },
        blockFrames = HostedBlockFrames,
        instanceClosing = { leaveSynthScreen() },
        changed = {
            synthScreen.chooserChanged(synths.generation)
            synthScreenAddress = synthScreen.address
            synthState = synths.state.also { announce(it.notice, synthState.notice) }
            if (synths.waitingForStream) watchStream()
        },
        heldNotesEnded = audioEngine::hostedHeldNotesEnded,
    )

    private var watchingStream = false

    /** Until the sound output states its rate, asks again every quarter second; then the waiting synthesizer starts. */
    private fun watchStream() {
        if (watchingStream) return
        watchingStream = true
        main.postDelayed(object : Runnable {
            override fun run() {
                if (closed || !synths.waitingForStream) {
                    watchingStream = false
                    return
                }
                if (audioEngine.hostedAudio.streamRate() > 0) {
                    watchingStream = false
                    synths.streamReady()
                } else {
                    main.postDelayed(this, StreamWatchMillis)
                }
            }
        }, StreamWatchMillis)
    }

    /** Twice a second: held notes the engine ended because the hosted synthesizer fell behind are said on the screen. */
    private val endedNotesLook = object : Runnable {
        override fun run() {
            if (closed) return
            if (synths.lookForEndedNotes()) {
                // Said for each time, even when the words are those already shown.
                synthState = synths.state.also { announce(it.notice, shown = null) }
            }
            main.postDelayed(this, 500)
        }
    }

    private val midi: JammerMidiDestinationChooser = JammerMidiDestinationChooser(
        engine = audioEngine.midiPort,
        connector = AndroidMidiDestinationConnector(midiManager),
        store = store,
        profilesJson = { profiles },
        startOutput = { output, lost -> output.start { main.post { if (!closed) lost() } } },
        changed = { midiState = midi.state.also { announce(it.notice, midiState.notice) } },
    )

    var synthState by mutableStateOf(synths.state)
        private set
    var midiState by mutableStateOf(midi.state)
        private set

    /** The screen on the page and the instance it belongs to; see SynthScreen.kt. */
    private val synthScreen = SynthScreenLink(closedScreen = ::debugHostedScreenClosed)

    /** The instance that sounds now, by which its screen is asked for; null while none sounds. */
    var synthScreenAddress by mutableStateOf<SynthScreenAddress?>(null)
        private set

    /** Whether the chosen synthesizer states a screen of its own. */
    val chosenSynthHasScreen: Boolean get() = synthState.chosen in synthConnector.withScreens

    /** The page shows [screen] of the instance at [at]; false, and the screen closed, when that instance no longer sounds. */
    fun showSynthScreen(screen: AutoCloseable, at: SynthScreenAddress): Boolean = synthScreen.show(screen, at)

    /** The page leaves [screen]; it is closed. */
    fun hideSynthScreen(screen: AutoCloseable) = synthScreen.hidden(screen)

    /** The screen is closed before the instance it belongs to: the chooser calls this first wherever it closes an instance. */
    private fun leaveSynthScreen() {
        synthScreen.leave()
        synthScreenAddress = null
    }

    /**
     * A fall-back or a failure is said on whatever screen the jammist is on,
     * the button-field included; the menu keeps it until the next choice.
     */
    private fun announce(notice: String?, shown: String?) {
        if (notice != null && notice != shown && !closed) {
            Toast.makeText(context, notice, Toast.LENGTH_LONG).show()
        }
    }

    private val midiDevices = object : MidiManager.DeviceCallback() {
        override fun onDeviceAdded(device: MidiDeviceInfo) = midi.refresh()
        override fun onDeviceRemoved(device: MidiDeviceInfo) = midi.refresh()
    }

    private val midiUmpDevices = object : MidiManager.DeviceCallback() {
        override fun onDeviceAdded(device: MidiDeviceInfo) = midi.refresh()
        override fun onDeviceRemoved(device: MidiDeviceInfo) = midi.refresh()
    }

    private val packages = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = synths.refresh()
    }

    init {
        main.postDelayed(endedNotesLook, 500)
        @Suppress("DEPRECATION")
        midiManager?.registerDeviceCallback(midiDevices, main)
        if (Build.VERSION.SDK_INT >= 33) {
            midiManager?.registerDeviceCallback(MidiManager.TRANSPORT_UNIVERSAL_MIDI_PACKETS, context.mainExecutor, midiUmpDevices)
        }
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addAction(Intent.ACTION_PACKAGE_CHANGED)
            addDataScheme("package")
        }
        // Package changes are broadcasts of the system alone; no other app need reach this receiver.
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(packages, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(packages, filter)
        }
        synths.refresh()
        midi.refresh()
    }

    fun chooseSynth(identity: String, presetIndex: Int = OutputChoiceStore.NoPreset) {
        synthSettingsError = null
        synths.choose(identity, presetIndex)
    }

    fun dismissSynthSetup() {
        synthSettingsError = null
        synths.dismissSetup()
    }

    val samsungBatterySettings: Boolean get() = Build.MANUFACTURER.equals("samsung", ignoreCase = true)

    var synthSettingsError by mutableStateOf<String?>(null)
        private set

    /** A user action opens settings; Jammer never grants itself power exemptions or changes other apps. */
    fun openSynthSettings(battery: Boolean) {
        val plugin = synthState.setup ?: return
        synthSettingsError = null
        val appDetails = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${plugin.packageName}"))
        val candidates = if (battery && samsungBatterySettings) listOf("com.samsung.android.lool", "com.samsung.android.sm").map { settingsPackage ->
            Intent("com.samsung.android.sm.ACTION_OPEN_CHECKABLE_LISTACTIVITY")
                .setPackage(settingsPackage)
                .putExtra("activity_type", 1) // Samsung's documented Deep sleeping apps list.
        } else listOf(appDetails)
        for (intent in candidates) {
            try {
                context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return
            } catch (_: android.content.ActivityNotFoundException) {
                // A different Android version may not provide the vendor screen.
            } catch (_: SecurityException) {
                // Try the other vendor package without sending the jammist to a different screen.
            }
        }
        synthSettingsError = if (battery && samsungBatterySettings)
            "Deep sleeping apps could not be opened. Find Deep sleeping apps in your phone's Settings, then follow the steps above."
        else
            "App settings could not be opened. Find ${plugin.settingsAppName} in your phone's Settings, enable it, then return to Jammer."
    }

    /**
     * "Retry", shown while no synthesizer can sound: the sound output is
     * started if it is not running, and the chosen synthesizer is started
     * again.
     */
    fun retrySynth() {
        if (audioEngine.start()) synths.retry() else synths.soundOutputFailed()
    }

    /** The sound output could not be opened: the chooser says that no synthesizer can sound, and offers "Retry". */
    fun soundOutputFailed() = synths.soundOutputFailed()

    fun chooseMidiDestination(identity: String?) = midi.choose(identity)

    fun chooseMidiRoute(route: String) = midi.chooseRoute(route)
    fun chooseMidiReceivingSynth(profileId: String?) = midi.chooseReceivingSynth(profileId)

    /** The app is in the foreground: the stored choices play again. */
    fun resume() {
        synths.resume()
        midi.resume()
    }

    /** The app leaves the foreground: every held note is released at each receiver, and each is closed. */
    fun suspend() {
        synths.suspend()
        midi.suspend()
        audioManager?.abandonAudioFocusRequest(focusRequest)
    }

    override fun close() {
        if (closed) return
        suspend()
        closed = true
        midiManager?.unregisterDeviceCallback(midiDevices)
        if (Build.VERSION.SDK_INT >= 33) midiManager?.unregisterDeviceCallback(midiUmpDevices)
        runCatching { context.unregisterReceiver(packages) }
        synthConnector.close()
    }
}

private fun hostedAudioAttributes(): AudioAttributes =
    AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()

private class SharedPreferencesKeyValue(context: Context) : OutputChoiceKeyValue {
    private val preferences = context.getSharedPreferences("jammer-outputs", Context.MODE_PRIVATE)
    override fun read(): Map<String, String> = preferences.all.mapNotNull { (key, value) -> (value as? String)?.let { key to it } }.toMap()
    override fun replace(values: Map<String, String>) {
        preferences.edit().clear().apply { values.forEach { (key, value) -> putString(key, value) } }.apply()
    }
}

/**
 * Installed AAP (Audio Plugins For Android) synthesizers, through the Java
 * wrapper of the AAP host library. It lists and binds; the plug-in's package
 * version is read from Android, because the plug-ins state none themselves
 * and a receiver profile matches one exact build.
 */
private class AapSynthConnector(
    private val context: Context,
    private val main: Handler,
    private val captureIntent: Intent?,
    private val hostedAudio: HostedAudioEngine,
) : HostedSynthConnector, AutoCloseable {
    private var host: AapHost? = null
    /** The instance whose open was answered last, read on the main thread as the answer is handed on. */
    var lastOpened: AapHost.Instance? = null
        private set
    /** The identities of the listed synthesizers that state a screen of their own. */
    var withScreens: Set<String> = emptySet()
        private set
    private var unavailable: String? = null

    override fun unavailable(): String? = unavailable

    private fun host(): AapHost? {
        if (host == null && unavailable == null) {
            try {
                host = AapHost(context)
            } catch (error: Throwable) {
                Log.w(OutputsLogTag, "The AAP host library could not be loaded", error)
                unavailable = error.message ?: error.javaClass.simpleName
            }
        }
        return host
    }

    override fun plugins(): List<HostedSynthPlugin> {
        host() ?: return emptyList()
        val listed = try {
            AapHost.plugins(context)
        } catch (error: Throwable) {
            Log.w(OutputsLogTag, "The AAP host library could not list plug-ins", error)
            return emptyList()
        }
        withScreens = listed.filter { it.hasScreen }.map { HostedSynthPlugin(it.packageName, it.pluginId, "", "", 0, false).identity }.toSet()
        return listed.filter { it.category.contains("Instrument", ignoreCase = true) }.mapNotNull { plugin ->
            val installed = runCatching { context.packageManager.getPackageInfo(plugin.packageName, 0) }.getOrNull() ?: return@mapNotNull null
            // The app can be removed between metadata discovery and this lookup.
            val availability = runCatching {
                when (context.packageManager.getApplicationEnabledSetting(plugin.packageName)) {
                    PackageManager.COMPONENT_ENABLED_STATE_DISABLED_UNTIL_USED -> SynthAvailability.Sleeping
                    PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                    PackageManager.COMPONENT_ENABLED_STATE_DISABLED_USER -> SynthAvailability.Disabled
                    else -> if (installed.applicationInfo?.enabled == false) SynthAvailability.Disabled else SynthAvailability.Ready
                }
            }.getOrNull() ?: return@mapNotNull null
            HostedSynthPlugin(
                packageName = plugin.packageName,
                pluginId = plugin.pluginId,
                displayName = plugin.displayName,
                versionName = installed.versionName.orEmpty(),
                versionCode = installed.longVersionCode,
                hasMidi2Port = plugin.hasMidi2Port,
                availability = availability,
                settingsAppName = installed.applicationInfo?.loadLabel(context.packageManager)?.toString()
                    ?.takeIf { it.isNotBlank() } ?: plugin.displayName,
            )
        }
    }

    override fun open(plugin: HostedSynthPlugin, presetIndex: Int, result: (Result<HostedSynthInstance>) -> Unit) {
        val host = host()
        if (host == null) {
            result(Result.failure(IllegalStateException("the AAP host library could not be loaded: $unavailable")))
            return
        }
        Thread({
            var aap: AapHost.Instance? = null
            val opened = try {
                // The plug-in renders at the output stream's own rate, which the stream plays unconverted;
                // it is opened only once the stream has started and states it.
                val rate = awaitStreamRate(hostedAudio::streamRate) ?: throw HostedStreamNotReady()
                val instance = host.open(plugin.packageName, plugin.pluginId, rate, HostedBlockFrames, presetIndex)
                aap = instance
                Result.success(debugHostedInstance(context, captureIntent, plugin, rate, HostedBlockFrames, AapInstance(instance, rate)))
            } catch (error: Throwable) {
                Log.w(OutputsLogTag, "Could not start ${plugin.identity}", error)
                Result.failure(error)
            }
            main.post { lastOpened = aap; result(opened) }
        }, "melo-hosted-synth-bind").apply { isDaemon = true; start() }
    }

    /** The plug-in's audio leaves through MeloPresto Jammer's one output stream. */
    override fun audioSink(): HostedAudioSink = debugHostedSink(EngineAudioSink(hostedAudio, HostedBlockFrames, observer = debugHostedRingObserver()))

    override fun close() {
        host?.close()
        host = null
    }
}

private class AapInstance(private val instance: AapHost.Instance, override val sampleRate: Int) : HostedSynthInstance {
    override val umpCapacityWords: Int = instance.umpCapacityWords()
    override val presetNames: List<String> = instance.presetNames().toList()
    override fun addUmp(words: IntArray, offset: Int, count: Int) = instance.addUmp(words, offset, count)
    override fun process(left: FloatArray, right: FloatArray): Boolean = instance.process(left, right)
    override fun close() = instance.close()
}

/**
 * Each writable port of each MIDI device Android lists. A choice is stored by
 * what does not change when the device is plugged in again: its kind, maker,
 * product, name and serial number, the transport and the port's number.
 */
private class AndroidMidiDestinationConnector(private val midiManager: MidiManager?) : MidiDestinationConnector {
    private val opener = midiManager?.let(::AndroidMidiDestinationOpener)
    private var listed: Map<String, Pair<AndroidMidiDestination, Int>> = emptyMap()

    override fun destinations(): List<MidiPortDestination> {
        val manager = midiManager ?: return emptyList()
        val found = AndroidMidiDestinationCatalog(manager).destinations().flatMap { device ->
            device.info.ports.filter { it.type == MidiDeviceInfo.PortInfo.TYPE_INPUT }.map { port ->
                val properties = device.info.properties
                fun text(key: String) = properties.getString(key).orEmpty()
                val identity = listOf(
                    "midi:${device.info.type}",
                    text(MidiDeviceInfo.PROPERTY_MANUFACTURER),
                    text(MidiDeviceInfo.PROPERTY_PRODUCT),
                    device.name,
                    text(MidiDeviceInfo.PROPERTY_SERIAL_NUMBER),
                    device.transport.name,
                    port.portNumber.toString(),
                ).joinToString("|")
                MidiPortDestination(identity, device.name, port.portNumber, port.name.orEmpty(), device.target()) to (device to port.portNumber)
            }
        }
        listed = found.associate { (destination, device) -> destination.identity to device }
        return found.map { it.first }
    }

    override fun open(destination: MidiPortDestination, result: (Result<RealtimePacketSink>) -> Unit) {
        val (device, portNumber) = listed[destination.identity]
            ?: return result(Result.failure(IllegalStateException("the MIDI destination is no longer present")))
        val opener = opener ?: return result(Result.failure(IllegalStateException("this device has no MIDI service")))
        opener.open(device, portNumber, result)
    }
}
