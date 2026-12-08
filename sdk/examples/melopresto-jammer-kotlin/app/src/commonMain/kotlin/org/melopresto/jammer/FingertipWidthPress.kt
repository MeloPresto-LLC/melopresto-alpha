// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.roundToInt
import kotlin.time.TimeSource

/** The caption of the press box, as the owner worded it. */
internal const val FingertipPressCaption = "Hold one hand's index and middle fingers together, side-by-side, and press this box with both fingers together"

/** Measures one hand with the same gesture, three-press average, and drawing on Android and iOS. */
@Composable
fun FingertipWidthPress(
    pxPerMm: Double,
    standardWidthMm: Double,
    minimumWidthMm: Double,
    maximumWidthMm: Double,
    canMeasure: Boolean,
    onMeasured: (Double) -> Unit,
) {
    val density = LocalDensity.current
    val press = remember { TwoFingertipPress() }
    val series = remember { FingertipPressSeries() }
    val clock = remember { TimeSource.Monotonic.markNow() }
    var remaining by remember { mutableIntStateOf(series.remaining) }
    var message by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf<Double?>(null) }
    val printWidthPx = standardWidthMm.toFloat() * pxPerMm.toFloat()

    fun handle(state: TwoFingertipPress.State) {
        if (result != null) return
        when (state) {
            is TwoFingertipPress.State.Measured -> {
                val width = fingertipWidthMm(state.a, state.b, pxPerMm, minimumWidthMm, maximumWidthMm)
                if (width == null) {
                    message = "Hold the two fingers together and press again."
                    press.reset()
                } else {
                    val average = series.add(width)
                    remaining = series.remaining
                    if (average == null) {
                        message = null
                        press.reset()
                    } else {
                        message = "Fingertip width: ${(average * 10.0).roundToInt() / 10.0} mm"
                        result = average
                    }
                }
            }
            TwoFingertipPress.State.OneTouch -> message = "Press with two fingers, held together."
            TwoFingertipPress.State.TooManyTouches -> message = "Press with two fingers only."
            TwoFingertipPress.State.Holding, TwoFingertipPress.State.Waiting -> Unit
        }
    }
    LaunchedEffect(press) {
        while (true) {
            delay(50)
            handle(press.onTick(clock.elapsedNow().inWholeNanoseconds))
        }
    }
    LaunchedEffect(result) { result?.let { delay(1200); onMeasured(it) } }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val boxHeight = with(density) { (printWidthPx * 2.2f).toDp() }
        Box {
            Canvas(
                Modifier.fillMaxWidth().height(boxHeight)
                    .clip(RoundedCornerShape(12.dp))
                    .background(JammerPalette.Bone)
                    .border(2.dp, JammerPalette.Rosewood, RoundedCornerShape(12.dp))
                    .semantics { contentDescription = "Fingertip press box" }
                    .pointerInput(press) {
                        awaitPointerEventScope {
                            while (true) {
                                val event = awaitPointerEvent()
                                val down = event.changes.filter { it.pressed }
                                    .map { TwoFingertipPress.Point(it.position.x, it.position.y) }
                                handle(press.onTouches(down, clock.elapsedNow().inWholeNanoseconds))
                                event.changes.forEach { it.consume() }
                            }
                        }
                    },
            ) {
                val centre = Offset(size.width / 2f, size.height / 2f)
                val apart = printWidthPx * 0.84f
                drawFingerprint(Offset(centre.x - apart / 2f, centre.y), printWidthPx)
                drawFingerprint(Offset(centre.x + apart / 2f, centre.y), printWidthPx)
            }
            if (remaining > 0) Text(
                remaining.toString(),
                color = JammerPalette.Rosewood,
                fontSize = 56.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.align(Alignment.TopEnd).padding(end = 18.dp, top = 4.dp)
                    .semantics { contentDescription = "Presses to go: $remaining" },
            )
        }
        Text(FingertipPressCaption, style = MaterialTheme.typography.bodyLarge)
        if (remaining > 0) Text(
            if (remaining == 1) "1 press to go" else "$remaining presses to go",
            style = MaterialTheme.typography.titleMedium,
        )
        if (!canMeasure) Text("This phone cannot measure a fingertip; the instrument uses ${standardWidthMm.roundToInt()} mm.")
        message?.let { Text(it, style = MaterialTheme.typography.titleMedium) }
    }
}

/** A stylised fingerprint: an oval pad, bone inside, with nested rosewood ridge loops. */
private fun DrawScope.drawFingerprint(centre: Offset, width: Float) {
    val height = width * 1.3f
    val ridge = Stroke(width = width * 0.035f)
    drawOval(JammerPalette.Bone, Offset(centre.x - width / 2f, centre.y - height / 2f), Size(width, height))
    drawOval(JammerPalette.Rosewood, Offset(centre.x - width / 2f, centre.y - height / 2f), Size(width, height), style = ridge)
    val core = Offset(centre.x, centre.y - height * 0.06f)
    for (step in 1..6) {
        val scale = step / 7f
        val w = width * scale
        val h = height * scale
        drawArc(
            JammerPalette.Rosewood,
            startAngle = 150f,
            sweepAngle = 240f,
            useCenter = false,
            topLeft = Offset(core.x - w / 2f, core.y - h / 2f),
            size = Size(w, h),
            style = ridge,
        )
    }
}
