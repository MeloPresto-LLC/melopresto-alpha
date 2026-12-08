// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.layout.onSizeChanged
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.double
import kotlinx.serialization.json.int
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.JsonNull
import kotlin.math.roundToInt

private data class FieldLayout(
    val json: String,
    val size: IntSize,
    val anchor: String,
    val cells: List<JammerFieldDrawCell>,
    val diameterPx: Float,
)

internal enum class VolumePhase { Pressed, Released, Cancelled }

/** Delivers key transitions and field touches synchronously on the UI thread. */
class JammerFieldInput {
    internal var onVolumeButton: ((ShiftRockerKey, VolumePhase) -> Unit)? = null
    internal var generation by mutableStateOf(0)
        private set
    private var active = true
    private val fingers = mutableSetOf<Long>()
    private var touch: ((Long, Double, Double, Boolean) -> Unit)? = null

    internal fun bindTouches(handler: ((Long, Double, Double, Boolean) -> Unit)?) {
        fingers.clear()
        touch = handler
    }

    // Coordinates are fractions of the field, including out-of-bounds slides.
    // Only a new press can acquire a finger after rotation or an interruption.
    fun beginTouch(id: Long, x: Double, y: Double) {
        if (active && touch != null && fingers.add(id)) touch?.invoke(id, x, y, true)
    }

    fun moveTouch(id: Long, x: Double, y: Double) {
        if (active && id in fingers) touch?.invoke(id, x, y, true)
    }

    fun endTouch(id: Long) {
        if (fingers.remove(id)) touch?.invoke(id, 0.0, 0.0, false)
    }

    fun volumeButton(key: ShiftRockerKey, pressed: Boolean) {
        if (active) onVolumeButton?.invoke(key, if (pressed) VolumePhase.Pressed else VolumePhase.Released)
    }

    fun cancelVolumeButton(key: ShiftRockerKey) {
        if (active) onVolumeButton?.invoke(key, VolumePhase.Cancelled)
    }

    private fun cancelGestures() {
        fingers.clear()
        generation += 1
    }

    fun setSceneActive(active: Boolean) {
        if (this.active == active) return
        this.active = active
        if (!active) cancelGestures()
    }
}

/** Draws the actual Kernel button-field and routes every touch through Kernel hit testing. */
@Composable
fun JammerInstrumentScreen(
    geometry: KernelGeometry,
    monotonicNs: () -> Long,
    pxPerMm: Double,
    fingerWidthMm: Double,
    mirrored: Boolean = false,
    anchorNGen: Int = 0,
    anchorOctave: Int = 0,
    onNoteOn: (Int, Float, Long) -> Unit = { _, _, _ -> },
    onNoteOff: (Int, Long) -> Unit = { _, _ -> },
    onClose: () -> Unit = {},
    onShiftModeChanged: (Boolean) -> Unit = {},
    shiftPort: JammerShiftPort? = null,
    tuningCommands: List<InstrumentTuningCommand> = emptyList(),
    fieldInput: JammerFieldInput,
    nativeShiftIndicator: Boolean = false,
    nativeTouches: Boolean = false,
) {
    var paneSize by remember { mutableStateOf(IntSize.Zero) }
    var layout by remember { mutableStateOf<FieldLayout?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var activeNotes by remember { mutableStateOf<Set<Int>>(emptySet()) }
    var shiftActive by remember { mutableStateOf(false) }
    var pendingTuningPreset by remember { mutableStateOf<Int?>(null) }
    var pitchLabels by remember { mutableStateOf<Map<Pair<Int, Int>, String>?>(null) }
    val touchGeneration = fieldInput.generation
    val noteState = remember(touchGeneration) { PointerNoteState() }
    val shiftController = remember(touchGeneration) { ShiftCommandController() }
    val currentOnClose by rememberUpdatedState(onClose)
    val currentOnShiftModeChanged by rememberUpdatedState(onShiftModeChanged)

    fun capturedNs(): Long = monotonicNs().coerceAtLeast(1)

    fun publishShiftActive() {
        val active = shiftController.isShiftActive
        shiftPort?.setShiftActive(active)
        currentOnShiftModeChanged(active)
        shiftActive = active
        pendingTuningPreset = shiftController.pendingPresetIndex
        if (!shiftController.showsPitchNames) {
            pitchLabels = null
        } else if (pitchLabels == null) {
            val cells = layout?.cells.orEmpty()
            val flat = cells.joinToString(prefix = "[", postfix = "]") { "${it.nPer},${it.nGen}" }
            pitchLabels = runCatching {
                val names = Json.parseToJsonElement(shiftPort?.notePitchLabelsJson(flat) ?: "[]").jsonArray
                if (names.size != cells.size) emptyMap() else cells.mapIndexedNotNull { index, cell ->
                    val name = names[index].takeUnless { it == JsonNull }?.jsonPrimitive?.contentOrNull
                    name?.let { (cell.nPer to cell.nGen) to it }
                }.toMap()
            }.getOrDefault(emptyMap())
        }
    }

    fun applyShiftEffects(effects: ShiftEffects, timeNs: Long = capturedNs()) {
        effects.tuningPreset?.let { shiftPort?.selectTuningPreset(it, timeNs) }
        effects.transposeReference?.let { shiftPort?.transposeReference(it, timeNs) }
        if (effects.reconcileAllOff) {
            noteState.allOff().noteOffs.forEach { onNoteOff(it, timeNs) }
            activeNotes = emptySet()
        }
        publishShiftActive()
        if (effects.returnHome) {
            shiftPort?.silenceNow()
            currentOnClose()
        }
    }

    LaunchedEffect(paneSize, geometry, pxPerMm, fingerWidthMm, mirrored, anchorNGen, anchorOctave) {
        if (paneSize.width <= 0 || paneSize.height <= 0) return@LaunchedEffect
        runCatching {
            val json = geometry.paneLayoutJson(
                width = paneSize.width.toDouble(),
                height = paneSize.height.toDouble(),
                pxPerMm = pxPerMm,
                fingerWidthMm = fingerWidthMm,
                mirrored = mirrored,
                anchorNGen = anchorNGen,
                anchorOctave = anchorOctave,
            )
            parseLayout(json, geometry, paneSize)
        }.onSuccess {
            layout = it
            error = null
        }.onFailure {
            layout = null
            error = it.message ?: "Kernel geometry is unavailable"
        }
    }
    DisposableEffect(fieldInput, noteState, shiftController) {
        fieldInput.onVolumeButton = { key, phase ->
            val timeNs = capturedNs()
            val effects = when (phase) {
                VolumePhase.Cancelled -> shiftController.onRockerCancelled(key)
                else -> shiftController.onRockerChanged(key, phase == VolumePhase.Pressed, noteState)
            }
            applyShiftEffects(effects, timeNs)
        }
        onDispose { fieldInput.onVolumeButton = null }
    }
    DisposableEffect(geometry, layout, paneSize, noteState, shiftController, fieldInput, shiftPort) {
        val current = layout?.takeIf { it.size == paneSize }
        val prepared = current?.let { pane ->
            runCatching { geometry.prepareHits(pane.json) }
                .onFailure { error = it.message ?: "Kernel touch geometry is unavailable" }
                .getOrNull()
        }
        if (current != null && prepared != null) {
            val cells = current.cells.associateBy { FieldPoint(it.nPer, it.nGen) }
            val size = paneSize
            fieldInput.bindTouches { pointer, x, y, pressed ->
                val timeNs = capturedNs()
                if (!pressed) {
                    val changes = noteState.releasePointer(pointer)
                    changes.noteOffs.forEach { onNoteOff(it, timeNs) }
                    applyShiftEffects(shiftController.onPointerReleased(pointer), timeNs)
                } else {
                    val hits = runCatching { prepared.hits(x * size.width, y * size.height) }
                        .getOrDefault(emptyList())
                    if (shiftPort != null && (shiftController.isShiftActive || shiftController.shouldSuppressOrdinaryTouch(pointer))) {
                        val hit = hits.firstOrNull()
                        val delta = hit?.let { shiftPort.shiftDeltaFromDo0(it.nPer, it.nGen) }
                        val button = delta?.let { ShiftCommandButton(deltaFromDo0 = it, isTi0 = cells[hit]?.label == "Ti₀") }
                        applyShiftEffects(shiftController.onShiftTouch(pointer, button), timeNs)
                    } else {
                        val notes = hits.mapNotNull { cells[it]?.note2032 }.toSet()
                        val changes = noteState.replacePointer(pointer, notes)
                        changes.noteOffs.forEach { onNoteOff(it, timeNs) }
                        changes.noteOns.forEach { onNoteOn(it, 0.9f, timeNs) }
                    }
                }
                activeNotes = noteState.activeNotes()
            }
        }
        onDispose {
            fieldInput.bindTouches(null)
            prepared?.close()
            val timeNs = capturedNs()
            noteState.cancelForLifecycle().noteOffs.forEach { onNoteOff(it, timeNs) }
            shiftController.onLifecycleReset()
            shiftPort?.setShiftActive(false)
            currentOnShiftModeChanged(false)
            activeNotes = emptySet()
            shiftActive = false
            pendingTuningPreset = null
            pitchLabels = null
        }
    }
    val pitchNameForCell: ((Int, Int) -> String?)? = remember(pitchLabels) {
        val shown = pitchLabels
        if (shown == null) null else { nPer: Int, nGen: Int -> shown[nPer to nGen] }
    }

    Column(Modifier.fillMaxSize().background(JammerPalette.BrassBright)) {
        if (tuningCommands.isNotEmpty()) Row(Modifier.fillMaxWidth().height(88.dp).horizontalScroll(rememberScrollState())) {
            tuningCommands.forEach { command ->
                val detail = remember(command.tuningJson) {
                    val tuning = Json.parseToJsonElement(command.tuningJson).jsonObject
                    fun number(key: String): String = ((tuning.getValue(key).jsonPrimitive.double * 1000.0).roundToInt() / 1000.0).toString()
                    "Period ${number("period_cents")} · Generator ${number("generator_cents")} cents\nRe0 ${number("reference_tone_hz")} Hz · Diamond ${number("tone_diamond_x")}, ${number("tone_diamond_y")}"
                }
                Button(
                    enabled = shiftActive,
                    onClick = { applyShiftEffects(shiftController.onPresetSelection(command.index)) },
                    modifier = Modifier.padding(horizontal = 4.dp).width(300.dp).height(84.dp),
                ) {
                    val prefix = if (shiftActive && pendingTuningPreset == command.index) "Release Shift: " else "${command.index + 1}. "
                    Text("$prefix${command.label}\n$detail", fontSize = 11.sp)
                }
            }
        }
        Box(
            Modifier.weight(1f).fillMaxWidth()
                .semantics {
                    customActions = if (shiftActive) listOf(CustomAccessibilityAction("Return to menu from Shift") {
                        applyShiftEffects(ShiftEffects(reconcileAllOff = true, returnHome = true))
                        true
                    }) else emptyList()
                },
        ) {
        Box(
            Modifier.fillMaxSize()
                .onSizeChanged { paneSize = it }
                .then(if (nativeTouches) Modifier else Modifier.pointerInput(fieldInput, touchGeneration, layout) {
                    awaitPointerEventScope {
                        while (true) {
                            for (change in awaitPointerEvent().changes) {
                                val id = change.id.value
                                val x = change.position.x.toDouble() / size.width
                                val y = change.position.y.toDouble() / size.height
                                when {
                                    !change.pressed -> fieldInput.endTouch(id)
                                    !change.previousPressed -> fieldInput.beginTouch(id, x, y)
                                    else -> fieldInput.moveTouch(id, x, y)
                                }
                                change.consume()
                            }
                        }
                    }
                }),
        ) {
            val currentLayout = layout
            if (currentLayout != null) JammerFieldCanvas(
                cells = currentLayout.cells,
                activeNotes = activeNotes,
                pitchNameForCell = pitchNameForCell,
                shiftActive = shiftActive && !nativeShiftIndicator,
            )
        }
        error?.let {
            Text(
                text = it,
                color = JammerPalette.Rosewood,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 24.dp),
            )
        }
        }
    }
}

private fun parseLayout(json: String, geometry: KernelGeometry, size: IntSize): FieldLayout {
    val root = Json.parseToJsonElement(json).jsonObject
    val anchor = root.getValue("anchor").jsonObject.getValue("label").jsonPrimitive.content
    val diameter = root.getValue("active_diameter_px").jsonPrimitive.double.toFloat()
    val cells = root.getValue("cells").jsonArray.map { element ->
        val cell = element.jsonObject
        val point = cell.getValue("lattice_point").jsonObject
        val nPer = point.getValue("nPer").jsonPrimitive.int
        val nGen = point.getValue("nGen").jsonPrimitive.int
        val center = cell.getValue("center").jsonObject.toOffset()
        val vertices = cell.getValue("button_vertices").jsonArray.map { it.jsonObject.toOffset() }
        val path = vertices.toPath()
        val shadowPath = vertices.map { Offset(it.x + 1.6f, it.y + 2.3f) }.toPath()
        JammerFieldDrawCell(
            nPer = nPer,
            nGen = nGen,
            center = center,
            path = path,
            shadowPath = shadowPath,
            label = geometry.noteNameDisplayLabel(nPer, nGen),
            diatonic = geometry.isDiatonic(nGen),
            note2032 = geometry.noteForPeriodGenerator(nPer, nGen),
            diameterPx = diameter,
        )
    }
    return FieldLayout(json, size, anchor, cells, diameter)
}

private fun List<Offset>.toPath(): Path = Path().also { path ->
    forEachIndexed { index, point ->
        if (index == 0) path.moveTo(point.x, point.y) else path.lineTo(point.x, point.y)
    }
    path.close()
}

private fun kotlinx.serialization.json.JsonObject.toOffset(): Offset = Offset(
    x = getValue("x").jsonPrimitive.double.toFloat(),
    y = getValue("y").jsonPrimitive.double.toFloat(),
)
