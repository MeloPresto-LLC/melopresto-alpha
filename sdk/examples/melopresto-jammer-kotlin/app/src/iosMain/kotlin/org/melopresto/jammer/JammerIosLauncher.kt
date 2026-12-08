// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.window.ComposeUIViewController
import platform.UIKit.UIScreen
import platform.UIKit.UIViewController
import platform.Foundation.NSProcessInfo
import platform.Foundation.NSUserDefaults
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import org.melopresto.jammer.lesson.AppMode
import org.melopresto.jammer.lesson.JammerNavigation
import org.melopresto.jammer.lesson.PlayModePort
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.double

fun JammerIosViewController(
    noteSink: IosNoteEventSink,
    midiState: IosMidiMenuState,
    midiBridge: IosMidiMenuBridge,
    synthState: IosSynthMenuState,
    synthBridge: IosSynthMenuBridge,
    fieldInput: JammerFieldInput,
    onExit: () -> Unit,
    startInFreePlay: Boolean = false,
): UIViewController = ComposeUIViewController {
    val geometry = remember { IosKernelGeometry() }
    val defaults = remember { Json.parseToJsonElement(geometry.universalDefaultsJson()).jsonObject }
    val fingerWidthMm = remember(defaults) { defaults.getValue("fingertip_width_mm").jsonPrimitive.double }
    val minimumFingerWidthMm = remember(defaults) { defaults.getValue("fingertip_width_min_mm").jsonPrimitive.double }
    val maximumFingerWidthMm = remember(defaults) { defaults.getValue("fingertip_width_max_mm").jsonPrimitive.double }
    val preferences = remember { NSUserDefaults.standardUserDefaults }
    var selectedFingerWidthMm by remember {
        val saved = if (preferences.objectForKey("jammer.ios.fingerWidthMm") != null) preferences.doubleForKey("jammer.ios.fingerWidthMm") else fingerWidthMm
        mutableStateOf(saved.coerceIn(minimumFingerWidthMm, maximumFingerWidthMm))
    }
    var mirrored by remember { mutableStateOf(preferences.boolForKey("jammer.ios.mirrored")) }
    val navigation = remember(noteSink, startInFreePlay) {
        JammerNavigation(
            initialMode = if (startInFreePlay) AppMode.Play else AppMode.Menu,
            playModePort = PlayModePort(noteSink::setPlayModeActive),
        )
    }
    var appMode by remember(navigation) { mutableStateOf(navigation.mode) }
    var calibrating by remember { mutableStateOf(false) }
    DisposableEffect(navigation, noteSink) {
        onDispose {
            navigation.playMode.close()
            noteSink.onAllOff()
        }
    }
    JammerTheme {
        // UIKit's scale gives a first-run physical spacing estimate. Once the
        // player fits a hand, both the measurement and field use this scale.
        val pxPerMm = UIScreen.mainScreen.scale.toDouble() * 160.0 / 25.4
        if (appMode == AppMode.Play || appMode == AppMode.SynthScreen) {
            JammerInstrumentScreen(
                geometry = geometry,
                monotonicNs = { (NSProcessInfo.processInfo.systemUptime * 1_000_000_000.0).toLong() },
                pxPerMm = pxPerMm,
                fingerWidthMm = selectedFingerWidthMm,
                mirrored = mirrored,
                shiftPort = noteSink,
                fieldInput = fieldInput,
                nativeShiftIndicator = true,
                nativeTouches = true,
                onNoteOn = noteSink::onNoteOn,
                onNoteOff = noteSink::onNoteOff,
                onShiftModeChanged = navigation::onShiftModeChanged,
                onClose = {
                    navigation.returnToMenuFromShift()
                    appMode = navigation.mode
                    if (appMode == AppMode.Menu && synthState.editorOpen) synthBridge.closeSynthesizerScreen()
                },
            )
        } else if (appMode == AppMode.StageSetup || appMode == AppMode.StageFinish) {
            val finishing = appMode == AppMode.StageFinish
            JammerStagePlayScreen(
                finishing = finishing,
                steps = if (finishing) iosAfterStageSteps else iosBeforeStageSteps,
                onHome = { navigation.leaveStagePage(); appMode = navigation.mode },
                onStart = { navigation.startStagePlay(); appMode = navigation.mode },
            )
        } else {
            JammerMenuContent(
                state = JammerMenuState(
                    fingerWidthMm = selectedFingerWidthMm,
                    mirrored = mirrored,
                    synthesizers = synthState.synthesizers,
                    selectedSynthesizer = synthState.selectedSynthesizer,
                    synthesizerStatus = synthState.status,
                    synthesizerNotice = synthState.notice,
                    synthesizerHasScreen = synthState.hasScreen,
                    presets = synthState.presets,
                    selectedPreset = synthState.selectedPreset,
                    midiDestinations = midiState.destinations,
                    selectedMidiDestination = midiState.selectedDestination,
                    receivingSynths = midiState.receivingSynths,
                    selectedReceivingSynth = midiState.selectedReceivingSynth,
                    midiRoutes = midiState.routes,
                    selectedMidiRoute = midiState.selectedRoute,
                    midiStatus = midiState.status,
                    midiNotice = midiState.notice,
                    scoreAddress = midiState.scoreAddress,
                ),
                actions = JammerMenuActions(
                    play = { navigation.openPlay(); appMode = navigation.mode },
                    stagePlay = { navigation.prepareStagePlay(); appMode = navigation.mode },
                    exit = onExit,
                    fitHand = { calibrating = !calibrating },
                    mirror = { mirrored = it; preferences.setBool(it, forKey = "jammer.ios.mirrored") },
                    chooseSynthesizer = synthBridge::chooseSynthesizer,
                    choosePreset = synthBridge::choosePreset,
                    openSynthesizerScreen = {
                        navigation.openPlay()
                        appMode = navigation.mode
                        synthBridge.openSynthesizerScreen()
                    },
                    chooseMidiDestination = midiBridge::chooseDestination,
                    connectScore = midiBridge::connectScore,
                    chooseReceivingSynth = midiBridge::chooseReceivingSynth,
                    chooseMidiRoute = midiBridge::chooseRoute,
                ),
                calibrationContent = if (calibrating) {{
                    FingertipWidthPress(
                        pxPerMm = pxPerMm,
                        standardWidthMm = fingerWidthMm,
                        minimumWidthMm = minimumFingerWidthMm,
                        maximumWidthMm = maximumFingerWidthMm,
                        canMeasure = true,
                    ) { measured ->
                        selectedFingerWidthMm = measured
                        preferences.setDouble(measured, forKey = "jammer.ios.fingerWidthMm")
                        calibrating = false
                    }
                }} else null,
            )
        }
    }
}

private val iosBeforeStageSteps = listOf(
    StageStep("Guided Access", "In Settings, open Accessibility, then Guided Access and turn it on. After tapping Start Stage Play, triple-click the side button and choose Guided Access if asked. Keep Touch and Motion enabled and tap Start if shown."),
    StageStep("Do Not Disturb", "In Control Center, open Focus and choose Do Not Disturb. In Settings, check which people and apps your Focus lets through."),
    StageStep("Alarms", "In Clock, open Alarms and turn off any alarms due during your performance. Alarms can sound while Do Not Disturb is on."),
    StageStep("Incoming calls", "While you play, Jammer asks iPhone to keep audio going when a call appears as a banner. A full-screen call or a call you answer can still interrupt."),
)

private val iosAfterStageSteps = listOf(
    StageStep("Guided Access", "If you started Guided Access, triple-click the side button, unlock Guided Access and tap End. If you enabled Guided Access for the performance, return it to its previous setting in Settings."),
    StageStep("Do Not Disturb", "If you changed Focus for the performance, open Control Center and return to your usual setting."),
    StageStep("Alarms", "In Clock, turn back on any alarms you paused for the performance."),
)
