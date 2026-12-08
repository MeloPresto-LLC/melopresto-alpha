// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.app.ActivityManager
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Paint
import android.os.Build
import android.os.Bundle
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import android.view.Surface
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import java.util.Locale
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.draw.clipToBounds
import kotlin.math.roundToInt
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleOwner
import org.melopresto.jammer.lesson.AppMode
import org.melopresto.jammer.lesson.JammerNavigation
import org.melopresto.jammer.lesson.PlayModePort
import org.melopresto.jammer.lesson.StagePlayPort
import org.melopresto.jammer.uniffi.MeloApiException
import org.melopresto.jammer.uniffi.dtf0NoteForPeriodGenerator
import org.melopresto.jammer.uniffi.whobawiTouchHitsJson
import org.melopresto.jammer.uniffi.whobawiPaneLayoutJson
import org.melopresto.jammer.uniffi.isDiatonic
import org.melopresto.jammer.uniffi.noteNameDisplayLabel
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    internal var shiftRockerHandler: ((ShiftRockerKey, Boolean, Long) -> Boolean)? = null
    private var instrumentWindowPolicyEnabled = false
    private var requestedStagePinning = false
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        applyWindowPolicy(instrument = false)
        setContent { JammerTheme { JammerApp() } }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyWindowPolicy(instrumentWindowPolicyEnabled)
        }
    }

    private fun keyCaptureTime(event:KeyEvent?):Long = event?.let{inputEventClock.capture(it.eventTime)} ?: inputEventClock.now()

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        val shiftKey = keyCode.toShiftRockerKey()
        if (shiftKey != null && shiftRockerHandler?.invoke(shiftKey, true,keyCaptureTime(event)) == true) {
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent?): Boolean {
        val shiftKey = keyCode.toShiftRockerKey()
        if (shiftKey != null && shiftRockerHandler?.invoke(shiftKey, false,keyCaptureTime(event)) == true) {
            return true
        }
        return super.onKeyUp(keyCode, event)
    }

    fun setInstrumentWindowPolicy(enabled: Boolean) {
        instrumentWindowPolicyEnabled = enabled
        applyWindowPolicy(instrument = enabled)
    }

    internal fun setStagePinning(active: Boolean) {
        val activityManager = getSystemService(ActivityManager::class.java) ?: return
        if (active) {
            if (activityManager.lockTaskModeState != ActivityManager.LOCK_TASK_MODE_NONE) return
            requestedStagePinning = runCatching { startLockTask() }.onFailure {
                Log.w("JammerStage", "Couldn't request screen pinning", it)
            }.isSuccess
        } else if (requestedStagePinning) {
            requestedStagePinning = false
            if (activityManager.lockTaskModeState == ActivityManager.LOCK_TASK_MODE_PINNED) {
                runCatching { stopLockTask() }.onFailure {
                    Log.w("JammerStage", "Couldn't release screen pinning", it)
                }
            }
        }
    }

    private fun applyWindowPolicy(instrument: Boolean) {
        if (instrument) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.setDecorFitsSystemWindows(window, !instrument)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            if (instrument) {
                systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsetsCompat.Type.systemBars())
            } else {
                show(WindowInsetsCompat.Type.systemBars())
            }
        }
    }
}

@Composable
private fun JammerApp() {
    val context = LocalContext.current
    val activityIntent = (context as? ComponentActivity)?.intent
    val audioEngine = remember(context) { JammerAudioEngine.create(context.applicationContext) }
    // The two output choices (the synthesizer and the MIDI destination) outlive
    // every screen: they are made on the menu and heard on the button-field.
    val outputs = remember(context, audioEngine) {
        audioEngine?.let { JammerOutputs(context.applicationContext, it, activityIntent) }
    }
    val motionSample = remember { JammerMotionSampleHolder() }
    // Blue Axis haptics live entirely here in the UI: the Vibrator is an OS
    // service the kernel must never see. Rust owns the tilt-to-position math,
    // the tuning bend, and the decision that the cue applies; this runs the
    // motor while the kernel says so.
    val blueAxisHaptics = remember(context) {
        JammerBlueAxisHaptics(vibrator = context.blueAxisVibrator())
    }
    var pinStage by remember { mutableStateOf(false) }
    val navigation = remember(context) {
        JammerNavigation(
            playModePort = PlayModePort { active ->
                (context as? MainActivity)?.setInstrumentWindowPolicy(active)
            },
            stagePlayPort = StagePlayPort { active ->
                if (!active || pinStage) (context as? MainActivity)?.setStagePinning(active)
            },
        )
    }
    var appMode by remember { mutableStateOf<AppMode>(navigation.mode) }
    DisposableEffect(navigation) {
        onDispose { navigation.playMode.close() }
    }
    val runAudioSmoke = activityIntent?.getBooleanExtra(AudioSmokeIntentExtra, false) == true
    BackHandler {
        if (navigation.playMode.isActive) {
            navigation.back()
            return@BackHandler
        }
        if (GameFeature.standalone) {
            (context as? ComponentActivity)?.finish()
            return@BackHandler
        }
        navigation.back()
        appMode = navigation.mode
        if (appMode == AppMode.Exit) {
            (context as? ComponentActivity)?.finish()
        }
    }
    LaunchedEffect(audioEngine, runAudioSmoke) {
        if (runAudioSmoke) {
            // The engine makes no synthesizer's sound; the smoke check is that its library loaded,
            // its entry points registered and its output stream started.
            Log.i(AudioSmokeLogTag, "JammerAudioSmoke engine_started=${audioEngine?.start() == true}")
        }
    }
    LaunchedEffect(activityIntent, audioEngine) {
        if (activityIntent != null) {
            maybeStartJammerDebugBridge(activityIntent, audioEngine)
        }
    }
    DisposableEffect(context, audioEngine, motionSample) {
        val lifecycle = (context as? LifecycleOwner)?.lifecycle
        val sensorManager = context.applicationContext.getSystemService(SensorManager::class.java)
        val rotationSensor = sensorManager?.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR)
            ?: sensorManager?.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)
        val quaternion = FloatArray(4)
        val sensorListener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                if (event.sensor.type != Sensor.TYPE_GAME_ROTATION_VECTOR && event.sensor.type != Sensor.TYPE_ROTATION_VECTOR) {
                    return
                }
                SensorManager.getQuaternionFromVector(quaternion, event.values)
                motionSample.updateQuaternion(event.timestamp, quaternion, context.screenQuarterTurns())
                audioEngine?.submitMotionSample(motionSample)
                audioEngine?.realtimeMotionSnapshotJson()?.let {
                    JammerRealtimeOutputRegistry.current()?.updateMotion(it)
                }
                // Vibrate while the kernel says a Blue Note is held with the
                // Blue Axis at a just-intonation landing. Pure UI concern.
                audioEngine?.let { blueAxisHaptics.onCue(it.blueAxisConsonanceCue(), event.timestamp) }
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit
        }
        fun invalidateMotionSample() {
            motionSample.invalidate()
            audioEngine?.submitMotionSample(motionSample)
            blueAxisHaptics.stop()
        }
        fun registerMotionSensor() {
            if (sensorManager != null && rotationSensor != null) {
                val registered = sensorManager.registerListener(
                    sensorListener,
                    rotationSensor,
                    SensorManager.SENSOR_DELAY_GAME,
                )
                Log.i(MotionLogTag, "motion sensor type=${rotationSensor.type} registered=$registered")
            } else {
                invalidateMotionSample()
                Log.i(MotionLogTag, "motion sensor unavailable")
            }
        }
        fun unregisterMotionSensor() {
            sensorManager?.unregisterListener(sensorListener)
            invalidateMotionSample()
        }
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    val started = audioEngine?.start()
                    outputs?.resume()
                    if (started == false) outputs?.soundOutputFailed()
                    registerMotionSensor()
                }
                Lifecycle.Event.ON_PAUSE,
                Lifecycle.Event.ON_STOP -> {
                    JammerRealtimeOutputRegistry.current()?.reset("lifecycle-${event.name.lowercase()}")
                    unregisterMotionSensor()
                    // Each receiver is sent the release of what it holds
                    // before the engine that states those releases stops.
                    outputs?.suspend()
                    audioEngine?.stop()
                }
                else -> Unit
            }
        }
        val started = audioEngine?.start()
        outputs?.resume()
        if (started == false) outputs?.soundOutputFailed()
        registerMotionSensor()
        lifecycle?.addObserver(observer)
        onDispose {
            JammerRealtimeOutputRegistry.current()?.reset("sensor-dispose")
            lifecycle?.removeObserver(observer)
            unregisterMotionSensor()
            // Stop the debug bridge before destroying the engine so its worker
            // threads stop issuing native calls against a handle about to be
            // freed; the engine lock makes any straggler fail safely.
            stopJammerDebugBridge()
            outputs?.close()
            audioEngine?.stop()
            audioEngine?.destroy()
        }
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(PlateBackgroundColor)
    ) {
        if (GameFeature.standalone) {
            GameFeature.Screen(audioEngine) { (context as? ComponentActivity)?.finish() }
            return@Box
        }
        when (appMode) {
            AppMode.Menu -> JammerMenu(
                outputs = outputs,
                onSynthScreen = { navigation.openSynthScreen(); appMode = navigation.mode },
                onPlay = {
                    navigation.openPlay()
                    appMode = navigation.mode
                },
                onStagePlay = {
                    pinStage = false
                    navigation.prepareStagePlay()
                    appMode = navigation.mode
                },
                onExit = {
                    (context as? ComponentActivity)?.finish()
                },
            )
            AppMode.StageSetup, AppMode.StageFinish -> AndroidStagePlayScreen(
                finishing = appMode == AppMode.StageFinish,
                pinStage = pinStage,
                onPinStageChange = { pinStage = it },
                onHome = { navigation.leaveStagePage(); appMode = navigation.mode },
                onStart = { navigation.startStagePlay(); appMode = navigation.mode },
            )
            AppMode.Play -> JammerScaffoldField(audioEngine = audioEngine, onShiftModeChanged = navigation::onShiftModeChanged, onHome = { navigation.returnToMenuFromShift(); appMode = navigation.mode })
            AppMode.SynthScreen -> SynthScreenPage(outputs = outputs, audioEngine = audioEngine, onShiftModeChanged = navigation::onShiftModeChanged, onHome = { navigation.returnToMenuFromShift(); appMode = navigation.mode })
            AppMode.Exit -> Unit
        }
    }
}

private fun Context.screenQuarterTurns(): Int {
    @Suppress("DEPRECATION")
    val rotation = (this as? ComponentActivity)
        ?.windowManager
        ?.defaultDisplay
        ?.rotation
    return when (rotation) {
        Surface.ROTATION_90 -> 1
        Surface.ROTATION_180 -> 2
        Surface.ROTATION_270 -> 3
        else -> 0
    }
}

/** The device vibrator, via VibratorManager on API 31+ (older path below). */
private fun Context.blueAxisVibrator(): Vibrator? =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        getSystemService(Vibrator::class.java)
    }

@Composable
private fun JammerMenu(
    outputs: JammerOutputs?,
    onPlay: () -> Unit,
    onStagePlay: () -> Unit,
    onSynthScreen: () -> Unit,
    onExit: () -> Unit,
) {
    val context = LocalContext.current
    var calibration by remember(context, displayCalibrationKey()) { mutableStateOf(InstrumentCalibration.load(context)) }
    var calibrating by remember { mutableStateOf(false) }
    JammerMenuContent(
        state = JammerMenuState(fingerWidthMm = calibration.fingerWidthMm, mirrored = calibration.mirrored),
        actions = JammerMenuActions(
            play = onPlay,
            stagePlay = onStagePlay,
            exit = onExit,
            fitHand = { calibrating = !calibrating },
            mirror = { mirrored -> calibration = calibration.copy(mirrored = mirrored).also { it.save(context) } },
            chooseSynthesizer = { outputs?.chooseSynth(it) },
            choosePreset = { preset -> outputs?.synthState?.chosen?.let { outputs.chooseSynth(it, preset.toInt()) } },
            openSynthesizerScreen = onSynthScreen,
            chooseMidiDestination = { outputs?.chooseMidiDestination(it) },
            chooseReceivingSynth = { outputs?.chooseMidiReceivingSynth(it.ifEmpty { null }) },
            chooseMidiRoute = { outputs?.chooseMidiRoute(it) },
        ),
        calibrationContent = if (calibrating) {
            {
                FingertipWidthPress(
                    pxPerMm = calibration.pxPerMm,
                    standardWidthMm = UniversalDefaults.fingertipWidthMm,
                    minimumWidthMm = UniversalDefaults.fingertipWidthMinMm,
                    maximumWidthMm = UniversalDefaults.fingertipWidthMaxMm,
                    canMeasure = context.packageManager.hasSystemFeature(PackageManager.FEATURE_TOUCHSCREEN_MULTITOUCH),
                ) { width ->
                    calibration = calibration.copy(fingerWidthMm = width, measured = true).also { it.save(context) }
                    calibrating = false
                }
            }
        } else null,
        outputContent = { outputs?.let { JammerOutputChoices(it, onSynthScreen) } },
    )
}

@Composable
internal fun JammerScaffoldField(
    audioEngine: JammerAudioEngine?,
    calibration: InstrumentCalibration? = null,
    inputEnabled: Boolean = true,
    allowReferenceShift: Boolean = true,
    tuningCommands: List<InstrumentTuningCommand> = emptyList(),
    viewportNGen:Int=0,
    viewportOctave:Int=0,
    onShiftModeChanged: (Boolean) -> Unit = {},
    onHome: () -> Unit,
) {
    var paneSize by remember { mutableStateOf(IntSize.Zero) }
    val density = LocalDensity.current
    val instrumentContext = LocalContext.current
    val calibrationKey = displayCalibrationKey()
    val actualCalibration = calibration ?: remember(instrumentContext, calibrationKey) {InstrumentCalibration.load(instrumentContext)}
    val pxPerMm = actualCalibration.pxPerMm
    val layout = remember(paneSize, actualCalibration,viewportNGen,viewportOctave) {
        buildJammerLayout(paneSize, actualCalibration,viewportNGen,viewportOctave)
    }
    val drawCells = remember(layout) {
        layout.cells.map { cell ->
            JammerFieldDrawCell(
                nPer = cell.nPer,
                nGen = cell.nGen,
                center = cell.center,
                diameterPx = cell.buttonDiameterPx,
                path = cell.buttonPath,
                shadowPath = cell.buttonShadowPath,
                label = cell.label,
                diatonic = cell.isDiatonic,
                note2032 = cell.note2032,
            )
        }
    }
    DebugFieldRowReport(layout, paneSize, { layout.cells.map { it.center.y } }, { layout.cells.firstOrNull()?.buttonDiameterPx })
    val viewportLabel=remember(layout.layoutJson){if(layout.layoutJson.isEmpty())"selected note" else JSONObject(layout.layoutJson).getJSONObject("anchor").getString("label")}
    val noteState = remember { PointerNoteState() }
    val shiftController = remember { ShiftCommandController() }
    var activeNotes by remember { mutableStateOf<Set<Int>>(emptySet()) }
    var shiftActive by remember { mutableStateOf(false) }
    var pendingTuningPreset by remember { mutableStateOf<Int?>(null) }
    // The name of the pitch each note-button sounds, while the jammist chooses
    // a key by name (Shift, then Do0); null at every other time.
    var pitchLabels by remember { mutableStateOf<Map<JammerButton, String>?>(null) }
    // The Volume and touch handlers outlive a recomposition, so they read the
    // layout now on screen through this.
    val currentLayout by rememberUpdatedState(layout)
    val currentOnShiftModeChanged by rememberUpdatedState(onShiftModeChanged)
    DisposableEffect(layout.layoutJson,audioEngine) {
        onDispose {
            // A viewport/size change releases real voices through the normal
            // captured NoteOff path and suppresses held fingers until release.
            val changes=noteState.cancelForLifecycle()
            val captured=inputEventClock.now()
            changes.noteOffs.forEach {note->audioEngine?.noteOff2032(note,captured);JammerRealtimeOutputRegistry.current()?.noteOff2032(note)}
            shiftController.onLifecycleReset();audioEngine?.setShiftActive(false)
            currentOnShiftModeChanged(false)
            activeNotes=emptySet();shiftActive=false;pitchLabels=null
        }
    }
    val currentInputEnabled by rememberUpdatedState(inputEnabled)
    val currentAllowReferenceShift by rememberUpdatedState(allowReferenceShift)
    val currentOnHome by rememberUpdatedState(onHome)
    val context = instrumentContext
    val mainActivity = context as? MainActivity
    fun publishShiftActive() {
        val active = shiftController.isShiftActive
        audioEngine?.setShiftActive(active)
        currentOnShiftModeChanged(active)
        shiftActive = active
        pendingTuningPreset = shiftController.pendingPresetIndex
        // The names are read once, at the Do0 tap, and stay as they are until
        // Volume is released: they name the pitches before the change.
        if (!shiftController.showsPitchNames) {
            pitchLabels = null
        } else if (pitchLabels == null) {
            pitchLabels = audioEngine?.notePitchLabels(currentLayout.cells.map { JammerButton(it.nPer, it.nGen) })
        }
    }
    fun applyShiftEffects(effects: ShiftEffects,capturedNs:Long=inputEventClock.now()) {
        effects.tuningPreset?.let { index ->
            val queued = audioEngine?.selectTuningPreset(index,capturedNs) == true
            Log.i(ShiftLogTag, "prepared state queued=$queued index=$index")
        }
        effects.transposeReference?.let { delta ->
            val queued = audioEngine?.transposeReferenceByLatticeInterval(delta,capturedNs) == true
            Log.i(ShiftLogTag, "transpose queued=$queued nPer=${delta.nPer} nGen=${delta.nGen}")
        }
        if (effects.reconcileAllOff) {
            val noteChanges = noteState.allOff()
            for (note in noteChanges.noteOffs) {
                audioEngine?.noteOff2032(note,capturedNs)
                JammerRealtimeOutputRegistry.current()?.noteOff2032(note)
            }
            activeNotes = emptySet()
            Log.i(ShiftLogTag, "reconcile captured releases=${noteChanges.noteOffs.size}")
        }
        publishShiftActive()
        if (effects.returnHome) {
            audioEngine?.silenceNow()
            JammerRealtimeOutputRegistry.current()?.reset("shift-ti0-home")
            currentOnHome()
        }
    }
    val errorPaint = remember(density) {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = JammerPalette.Bone.toArgb()
            textAlign = Paint.Align.CENTER
            textSize = with(density) { 14.sp.toPx() }
        }
    }
    DisposableEffect(context, noteState, audioEngine, shiftController, mainActivity) {
        val lifecycle = (context as? LifecycleOwner)?.lifecycle
        fun resetForLifecycle() {
            shiftController.onLifecycleReset()
            noteState.cancelForLifecycle()
            audioEngine?.setShiftActive(false)
            currentOnShiftModeChanged(false)
            pitchLabels = null
            audioEngine?.allOff()
            activeNotes = emptySet()
            shiftActive = false
            JammerRealtimeOutputRegistry.current()?.reset("instrument-lifecycle")
        }
        mainActivity?.shiftRockerHandler = handler@{ key, pressed, capturedNs ->
            if (!currentInputEnabled || !currentAllowReferenceShift) return@handler true
            val effects = shiftController.onRockerChanged(key, pressed, noteState)
            Log.i(ShiftLogTag, "rocker key=$key pressed=$pressed active=${shiftController.isShiftActive}")
            applyShiftEffects(effects,capturedNs)
            true
        }
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_PAUSE,
                Lifecycle.Event.ON_STOP -> resetForLifecycle()
                else -> Unit
            }
        }
        lifecycle?.addObserver(observer)
        onDispose {
            mainActivity?.shiftRockerHandler = null
            lifecycle?.removeObserver(observer)
            resetForLifecycle()
        }
    }

    LaunchedEffect(inputEnabled) {
        if (!inputEnabled) {noteState.cancelForLifecycle();shiftController.onLifecycleReset();activeNotes=emptySet();shiftActive=false;pitchLabels=null}
    }
    val touchModifier = if (layout.error == null && layout.layoutJson.isNotEmpty()) {
        Modifier.pointerInput(layout.layoutJson) {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent()
                    var changed = false
                    for (change in event.changes) {
                        // Map the original Android event time into the connection's
                        // monotonic domain; do not timestamp after hit testing.
                        val capturedNs = inputEventClock.capture(change.uptimeMillis)
                        if (!currentInputEnabled) {change.consume();continue}
                        val pointerId = change.id.value
                        val suppressOrdinaryTouch =
                            shiftController.isShiftActive || shiftController.shouldSuppressOrdinaryTouch(pointerId)
                        val noteChanges = if (change.pressed && suppressOrdinaryTouch) {
                            val hitButton = layout.hitButton(change.position)
                                ?.takeIf { fieldContains(paneSize, change.position) }
                            val shiftButton = hitButton
                                ?.let { button -> audioEngine?.shiftDeltaFromDo0(button)?.let { delta ->
                                    ShiftCommandButton(delta, isTi0 = layout.cellForButton(button)?.label == "Ti₀")
                                } }
                            applyShiftEffects(shiftController.onShiftTouch(pointerId, shiftButton))
                            val hasShiftButton = shiftButton != null
                            Log.i(
                                ShiftLogTag,
                                "touch pointer=$pointerId active=${shiftController.isShiftActive} button=$hasShiftButton",
                            )
                            publishShiftActive()
                            NoteChanges()
                        } else if (change.pressed) {
                            noteState.replacePointer(pointerId, if (fieldContains(paneSize, change.position)) layout.hitNotes(change.position) else emptySet())
                        } else {
                            val releasedNotes = noteState.releasePointer(pointerId)
                            applyShiftEffects(shiftController.onPointerReleased(pointerId))
                            publishShiftActive()
                            releasedNotes
                        }
                        if (
                            noteChanges.noteOns.isNotEmpty() ||
                            noteChanges.noteOffs.isNotEmpty() ||
                            noteChanges.allOff
                        ) {
                            for (note in noteChanges.noteOffs) {
                                audioEngine?.noteOff2032(note, capturedNs)
                                JammerRealtimeOutputRegistry.current()?.noteOff2032(note)
                            }
                            if (noteChanges.allOff) {
                                audioEngine?.allOff()
                            }
                            for (note in noteChanges.noteOns) {
                                audioEngine?.noteOn2032(note, 0.9f, capturedNs)
                                JammerRealtimeOutputRegistry.current()?.noteOn2032(note, 0.9f)
                            }
                            changed = true
                        }
                        change.consume()
                    }
                    if (changed) {
                        activeNotes = noteState.activeNotes()
                    }
                }
            }
        }
    } else {
        Modifier
    }
    val pitchNameForCell: ((Int, Int) -> String?)? = remember(pitchLabels) {
        val shown = pitchLabels
        if (shown == null) null else { nPer: Int, nGen: Int -> shown[JammerButton(nPer, nGen)] }
    }

    Column(Modifier.fillMaxSize()) {
    if(tuningCommands.isNotEmpty()) {
        Row(Modifier.fillMaxWidth().height(88.dp).horizontalScroll(rememberScrollState())) {
            tuningCommands.forEach { command ->
                val tuning=remember(command.tuningJson){JSONObject(command.tuningJson)}
                val detail=remember(command.tuningJson){
                    fun number(key:String)=String.format(Locale.ROOT,"%.3f",tuning.getDouble(key)).trimEnd('0').trimEnd('.')
                    "Period ${number("period_cents")} · Generator ${number("generator_cents")} cents\nRe0 ${number("reference_tone_hz")} Hz · Diamond ${number("tone_diamond_x")}, ${number("tone_diamond_y")}"
                }
                Button(enabled=inputEnabled && shiftActive,onClick={applyShiftEffects(shiftController.onPresetSelection(command.index))},modifier=Modifier.padding(horizontal=4.dp).width(300.dp).height(84.dp)
                    .semantics {contentDescription="Shift preset ${command.index+1}: ${command.label}. $detail"}) {
                    val prefix=if(shiftActive && pendingTuningPreset==command.index)"Release Volume: " else "${command.index+1}. "
                    Text("$prefix${command.label}\n$detail",fontSize=11.sp)
                }
            }
        }
    }
    Box(Modifier.weight(1f).fillMaxWidth().clipToBounds()
        .semantics { contentDescription = "MeloPresto button field; ${viewportLabel} at center" }
        .then(touchModifier).onSizeChanged { paneSize = it }) {
    if (layout.error == null) {
        JammerFieldCanvas(
            cells = drawCells,
            activeNotes = activeNotes,
            pitchNameForCell = pitchNameForCell,
            shiftActive = shiftActive,
        )
    } else {
        Canvas(Modifier.fillMaxSize()) {
            drawContext.canvas.nativeCanvas.drawText(layout.error, size.width * 0.5f, size.height * 0.5f, errorPaint)
        }
    }
    // Expose the visible Kernel note locations to accessibility exploration.
    // Touches still use the parent field's original contact and Shift handlers.
    for(cell in layout.cells)if(cell.center.x>=0 && cell.center.x<paneSize.width && cell.center.y>=0 && cell.center.y<paneSize.height) {
        Box(Modifier.offset {IntOffset((cell.center.x-cell.buttonDiameterPx/2).roundToInt(),(cell.center.y-cell.buttonDiameterPx/2).roundToInt())}
            .size(with(density){cell.buttonDiameterPx.toDp()})
            .semantics {contentDescription=NoteButtonLabels.description(cell.label,pitchLabels?.get(JammerButton(cell.nPer,cell.nGen)))})
    }
    }
    }
}

private data class JammerLayout(
    val cells: List<JammerCell> = emptyList(),
    val layoutJson: String = "",
    val error: String? = null,
) {
    fun hitNotes(position: Offset): Set<Int> {
        if (layoutJson.isEmpty()) {
            return emptySet()
        }
        return try {
            val hitsJson = whobawiTouchHitsJson(
                layoutJson = layoutJson,
                x = position.x.toDouble(),
                y = position.y.toDouble(),
            )
            parseHitNotes(JSONArray(hitsJson))
        } catch (_: Throwable) {
            emptySet()
        }
    }

    fun hitButton(position: Offset): JammerButton? {
        if (layoutJson.isEmpty()) {
            return null
        }
        return try {
            val hitsJson = whobawiTouchHitsJson(
                layoutJson = layoutJson,
                x = position.x.toDouble(),
                y = position.y.toDouble(),
            )
            parseHitButtons(JSONArray(hitsJson)).firstOrNull()
        } catch (_: Throwable) {
            null
        }
    }

    fun cellForButton(button: JammerButton): JammerCell? =
        cells.firstOrNull { it.nPer == button.nPer && it.nGen == button.nGen }
}

data class JammerButton(
    val nPer: Int,
    val nGen: Int,
)

private val inputEventClock by lazy {InputEventClock(System::nanoTime,android.os.SystemClock::uptimeMillis)}

private data class JammerCell(
    val nPer: Int,
    val nGen: Int,
    val center: Offset,
    val buttonDiameterPx: Float,
    val buttonPath: Path,
    val buttonShadowPath: Path,
    val label: String,
    val isDiatonic: Boolean,
    /** The 2032 note number, or null where the 2032 note table holds no note. */
    val note2032: Int?,
)

private const val NotePack = "melo-canonical-solfa"
private const val AudioSmokeIntentExtra = "org.melopresto.jammer.AUDIO_SMOKE"
private const val AudioSmokeLogTag = "JammerAudioSmoke"
private const val ShiftLogTag = "JammerShift"
private const val MotionLogTag = "JammerMotion"
private const val ButtonShadowOffsetX = 1.6f
private const val ButtonShadowOffsetY = 2.3f

private val PlateBackgroundColor = JammerPalette.BrassBright

private fun buildJammerLayout(paneSize: IntSize, calibration: InstrumentCalibration,viewportNGen:Int,viewportOctave:Int): JammerLayout {
    if (paneSize.width <= 0 || paneSize.height <= 0) {
        return JammerLayout()
    }

    return try {
        val layoutJson = whobawiPaneLayoutJson(
            width = paneSize.width.toDouble(),
            height = paneSize.height.toDouble(),
            pxPerMm = calibration.pxPerMm,
            fingerWidthMm = calibration.fingerWidthMm,
            mirrored = calibration.mirrored,
            anchorNGen=viewportNGen,
            anchorOctave=viewportOctave,
        )
        val pane = JSONObject(layoutJson)
        val activeButtonDiameterPx = pane.getDouble("active_diameter_px").toFloat()
        val cells = parseCells(pane.getJSONArray("cells"), activeButtonDiameterPx)
        JammerLayout(cells = cells, layoutJson = layoutJson)
    } catch (error: Throwable) {
        // A Kernel refusal shows its message alone, without the binding's
        // field names (`MeloApiException.Api.text`).
        JammerLayout(error = (error as? MeloApiException.Api)?.text ?: error.message ?: "Rust layout unavailable")
    }
}

internal fun activeButtonDiameterPx(requestJson: JSONObject, pxPerMm: Double): Float =
    (requestJson.getJSONObject("field").getDouble("active_diameter_mm") * pxPerMm).toFloat()

private fun parseHitNotes(hitsJson: JSONArray): Set<Int> {
    val notes = mutableSetOf<Int>()
    for (index in 0 until hitsJson.length()) {
        val latticePoint = hitsJson.getJSONObject(index).latticeButton()
        val note = dtf0NoteForPeriodGenerator(
            nPer = latticePoint.nPer,
            nGen = latticePoint.nGen,
        )
        if (note != null) {
            notes += note.toInt()
        }
    }
    return notes
}

private fun parseHitButtons(hitsJson: JSONArray): List<JammerButton> {
    val buttons = ArrayList<JammerButton>(hitsJson.length())
    for (index in 0 until hitsJson.length()) {
        buttons += hitsJson.getJSONObject(index).latticeButton()
    }
    return buttons
}

private fun JSONObject.latticeButton(): JammerButton {
    val latticePoint = getJSONObject("lattice_point")
    return JammerButton(
        nPer = latticePoint.getInt("nPer"),
        nGen = latticePoint.getInt("nGen"),
    )
}

private fun parseCells(cellsJson: JSONArray, activeButtonDiameterPx: Float): List<JammerCell> {
    val cells = ArrayList<JammerCell>(cellsJson.length())
    for (index in 0 until cellsJson.length()) {
        val cellJson = cellsJson.getJSONObject(index)
        val latticePoint = cellJson.getJSONObject("lattice_point")
        val nPer = latticePoint.getInt("nPer")
        val nGen = latticePoint.getInt("nGen")
        val center = cellJson.getJSONObject("center").toOffset()
        val label = noteNameDisplayLabel(nPer, nGen, NotePack)
        cells += JammerCell(
            nPer = nPer,
            nGen = nGen,
            center = center,
            buttonDiameterPx = activeButtonDiameterPx,
            buttonPath = cellJson.getJSONArray("button_vertices").toPath(),
            buttonShadowPath = cellJson.getJSONArray("button_vertices").toPath().apply {
                translate(Offset(ButtonShadowOffsetX, ButtonShadowOffsetY))
            },
            label = label,
            isDiatonic = isDiatonic(nGen),
            note2032 = dtf0NoteForPeriodGenerator(nPer, nGen)?.toInt(),
        )
    }
    return cells
}

private fun JSONArray.toPath(): Path {
    val path = Path()
    for (index in 0 until length()) {
        val point = getJSONObject(index).toOffset()
        if (index == 0) {
            path.moveTo(point.x, point.y)
        } else {
            path.lineTo(point.x, point.y)
        }
    }
    path.close()
    return path
}

private fun JSONObject.toOffset(): Offset = Offset(
    x = getDouble("x").toFloat(),
    y = getDouble("y").toFloat(),
)

private fun Int.toShiftRockerKey(): ShiftRockerKey? = when (this) {
    KeyEvent.KEYCODE_VOLUME_UP -> ShiftRockerKey.VolumeUp
    KeyEvent.KEYCODE_VOLUME_DOWN -> ShiftRockerKey.VolumeDown
    else -> null
}
