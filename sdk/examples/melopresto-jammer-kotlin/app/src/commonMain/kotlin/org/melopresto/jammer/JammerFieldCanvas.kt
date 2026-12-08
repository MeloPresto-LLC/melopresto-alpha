// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp

/** All visual facts of a Kernel note-button, shared by the Android and iOS renderers. */
data class JammerFieldDrawCell(
    val nPer: Int,
    val nGen: Int,
    val center: Offset,
    val diameterPx: Float,
    val path: Path,
    val shadowPath: Path,
    val label: String,
    val diatonic: Boolean,
    val note2032: Int?,
)

private data class FieldTextLayouts(
    val noteDark: TextLayoutResult,
    val noteLight: TextLayoutResult,
    val pitchDark: TextLayoutResult?,
    val pitchLight: TextLayoutResult?,
)

/** The native iPhone layer and Android canvas share the same lettering and baseline. */
object JammerShiftIndicator {
    const val text = "SHIFT"
    const val size = 13
    const val insetPx = 18f
    val inkArgb: Int get() = JammerPalette.Rosewood.toArgb()
}

private val ShiftIndicatorFontSize = JammerShiftIndicator.size.sp
private const val ShiftIndicatorInsetPx = JammerShiftIndicator.insetPx

/** The same button shapes, colours, and label sizing on both phone platforms. */
@Composable
fun JammerFieldCanvas(
    cells: List<JammerFieldDrawCell>,
    activeNotes: Set<Int>,
    modifier: Modifier = Modifier,
    pitchNameForCell: ((Int, Int) -> String?)? = null,
    shiftActive: Boolean = false,
) {
    val density = LocalDensity.current.density
    val textMeasurer = rememberTextMeasurer()
    val textSizePx = remember(cells, textMeasurer, density) {
        if (cells.isEmpty()) 0f else {
            val measuringSize = (NoteButtonLabels.MeasuringTextSizePx / density).sp
            val widestNote = cells.maxOf {
                textMeasurer.measure(it.label, style = TextStyle(fontSize = measuringSize, fontWeight = FontWeight.Normal)).size.width.toFloat()
            }
            val widestPitch = NoteButtonLabels.WidestPitchNameSamples.maxOf {
                textMeasurer.measure(it, style = TextStyle(fontSize = measuringSize, fontWeight = FontWeight.Bold)).size.width.toFloat()
            }
            val widestLine = maxOf(widestNote, widestPitch)
            NoteButtonLabels.textSizePx(cells.minOf { it.diameterPx }, widestLine)
        }
    }
    val labels = remember(cells, textSizePx, density, pitchNameForCell) {
        cells.map { cell ->
            val baseStyle = TextStyle(
                fontSize = (textSizePx / density).sp,
                fontWeight = FontWeight.Normal,
                textAlign = TextAlign.Center,
            )
            val darkStyle = baseStyle.copy(color = JammerPalette.Rosewood)
            val lightStyle = baseStyle.copy(color = JammerPalette.Bone)
            val pitchName = pitchNameForCell?.invoke(cell.nPer, cell.nGen)
            val pitchDarkStyle = darkStyle.copy(fontWeight = FontWeight.Bold)
            val pitchLightStyle = lightStyle.copy(fontWeight = FontWeight.Bold)
            FieldTextLayouts(
                noteDark = textMeasurer.measure(cell.label, style = darkStyle),
                noteLight = textMeasurer.measure(cell.label, style = lightStyle),
                pitchDark = pitchName?.let { textMeasurer.measure(it, style = pitchDarkStyle) },
                pitchLight = pitchName?.let { textMeasurer.measure(it, style = pitchLightStyle) },
            )
        }
    }
    Canvas(modifier.fillMaxSize()) {
        for ((index, cell) in cells.withIndex()) {
            val active = cell.note2032 in activeNotes
            val fill = when {
                active -> JammerPalette.Brass
                cell.note2032 == null -> JammerPalette.Rosewood.copy(alpha = 0.6f)
                cell.diatonic -> JammerPalette.Bone
                else -> JammerPalette.Rosewood
            }
            val stroke = when {
                active || cell.note2032 == null || cell.diatonic -> JammerPalette.Rosewood
                else -> JammerPalette.Bone
            }
            drawPath(cell.shadowPath, Color(0x66000000))
            drawPath(cell.path, fill)
            drawPath(cell.path, stroke, style = Stroke(width = 1.5f))
            val useDarkInk = active || cell.diatonic
            val prepared = labels[index]
            val noteLabel = if (useDarkInk) prepared.noteDark else prepared.noteLight
            val pitchLabel = if (useDarkInk) prepared.pitchDark else prepared.pitchLight
            val upperBaseline = if (pitchLabel == null) {
                NoteButtonLabels.singleLineBaselineY(cell.center.y, textSizePx)
            } else {
                NoteButtonLabels.noteNameBaselineY(cell.center.y, textSizePx)
            }
            drawText(noteLabel, topLeft = Offset(cell.center.x - noteLabel.size.width / 2f, upperBaseline - noteLabel.firstBaseline))
            if (pitchLabel != null) {
                val lowerBaseline = NoteButtonLabels.pitchNameBaselineY(cell.center.y, textSizePx)
                drawText(pitchLabel, topLeft = Offset(cell.center.x - pitchLabel.size.width / 2f, lowerBaseline - pitchLabel.firstBaseline))
            }
        }
        if (shiftActive) {
            val indicator = textMeasurer.measure(
                JammerShiftIndicator.text,
                style = TextStyle(color = JammerPalette.Rosewood, fontSize = ShiftIndicatorFontSize, fontWeight = FontWeight.Bold),
            )
            val baselineY = ShiftIndicatorInsetPx + ShiftIndicatorFontSize.toPx()
            drawText(
                indicator,
                topLeft = Offset(ShiftIndicatorInsetPx, baselineY - indicator.firstBaseline),
            )
        }
    }
}
