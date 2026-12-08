// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.hardware.display.DisplayManager
import android.util.Log
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.melopresto.jammer.aaphost.AapSynthScreen
import org.melopresto.jammer.aaphost.ScreenMessageGate

private const val SynthScreenLogTag = "JammerSynthScreen"
private val PageText = Color(0xFFF4F0DE)
private val PageNotice = Color(0xFFFFC66D)
private val PanelBackground = Color(0xFF15120E)
private val MoveOverlay = Color(0x33FFC66D)

/**
 * The instance that sounds now, by which its own screen is asked for: the
 * plug-in app's package, its plug-in identifier and the instance's
 * identifier in that app. [generation] is the synthesizer chooser's count of
 * choices when the instance started, so that an address from an earlier
 * choice is known to be stale.
 */
internal data class SynthScreenAddress(
    val generation: Int,
    val packageName: String,
    val pluginId: String,
    val instanceId: Int,
)

/**
 * Ties the screen on the page to the instance it belongs to, so that the
 * screen is closed before that instance is: [JammerOutputs] calls [leave]
 * before every choice and before the app leaves the foreground, and
 * [chooserChanged] after every change of the synthesizer chooser, which
 * counts its choices; a change of that count means the instance is gone.
 * Used on the main thread alone.
 */
internal class SynthScreenLink(
    /** Told the instance identifier of a screen that was shown, after it is closed. */
    private val closedScreen: (Int) -> Unit = {},
) {
    /** The instance that sounds now, by which its screen is asked for; null while none sounds. */
    var address: SynthScreenAddress? = null
        private set
    private var shown: AutoCloseable? = null

    /** A new instance sounds. */
    fun started(address: SynthScreenAddress) {
        leave()
        this.address = address
    }

    /** The page shows [screen], asked for at [at]. A screen of an instance that no longer sounds is closed at once. */
    fun show(screen: AutoCloseable, at: SynthScreenAddress): Boolean {
        if (at != address) {
            runCatching { screen.close() }
            return false
        }
        if (shown !== screen) shown?.let { runCatching { it.close() } }
        shown = screen
        return true
    }

    /**
     * The page leaves [screen]: it is closed, if it is the one shown. Every
     * screen handed to [show] is either the one shown or already closed.
     */
    fun hidden(screen: AutoCloseable) {
        if (shown === screen) closeShown()
    }

    private fun closeShown() {
        val screen = shown ?: return
        shown = null
        runCatching { screen.close() }
        address?.let { closedScreen(it.instanceId) }
    }

    fun chooserChanged(generation: Int) {
        if (address != null && address?.generation != generation) leave()
    }

    /** Closes the screen and forgets the instance. */
    fun leave() {
        closeShown()
        address = null
    }
}

/** A size in pixels. */
internal data class PixelSize(val width: Int, val height: Int)

/**
 * The bounds on a synthesizer's screen. The size the plug-in app states
 * comes from another app, so it is bounded before it sizes a view: 8192 is
 * more than twice the width of a 4K desktop screen (3840), the largest these
 * desktop screens were drawn for, and no more than the texture size the
 * graphics hardware of phones supports (commonly 8192 to 16384), so a
 * surface of that size can still be drawn.
 *
 * The size MeloPresto Jammer asks a plug-in app to draw its screen at is
 * bounded twice: by [MaxSidePx] on a side, and by [MaxDrawnPixels] in all.
 * A plug-in app built with JUCE (the framework the measured synthesizer
 * apps are built with) draws its whole laid-out screen into one new array
 * of four bytes a pixel in its own Java heap, whose limit on the emulator
 * is 192 MiB: asked for 8304 by 5176 pixels, one stopped on an
 * allocation of 171,926,032 bytes. When the page closes the screen, the app
 * lets the array go (ten openings enlarged to the bound left its heap
 * level); when MeloPresto Jammer's process is killed with the screen open,
 * the app keeps it, and at this bound stopped at the fifth such kill.
 * 8,388,608 pixels (2048 by 4096) is 32 MiB in that array; a screen
 * enlarged further is drawn at the bounded size and enlarged as a picture
 * for the rest.
 */
internal object SynthScreenLimit {
    const val MaxSidePx = 8192
    const val MaxDrawnPixels = 8_388_608L

    /**
     * Whether a size the plug-in app states for its own screen can be shown: positive and at most [MaxSidePx] on a
     * side, the surface limit. A size it chose itself it has already drawn, so [MaxDrawnPixels] does not apply: that
     * bound limits what MeloPresto Jammer asks for.
     */
    fun admits(width: Int, height: Int): Boolean = width in 1..MaxSidePx && height in 1..MaxSidePx

    /** Whether MeloPresto Jammer may ask for [size]: within both bounds. */
    fun mayAsk(size: PixelSize): Boolean = admits(size.width, size.height) && size.width.toLong() * size.height <= MaxDrawnPixels

    /** The size to ask a plug-in app to draw a screen shown [width] by [height] at: that size, shrunk with its shape kept to within the bounds; null for a size that is not positive. */
    fun drawnSize(width: Int, height: Int): PixelSize? {
        if (width <= 0 || height <= 0) return null
        val area = width.toDouble() * height
        val shrink = minOf(1.0, MaxSidePx.toDouble() / width, MaxSidePx.toDouble() / height, kotlin.math.sqrt(MaxDrawnPixels / area))
        if (shrink >= 1.0) return PixelSize(width, height)
        return PixelSize(kotlin.math.floor(width * shrink).toInt().coerceAtLeast(1), kotlin.math.floor(height * shrink).toInt().coerceAtLeast(1))
    }
}

/**
 * How the "Synthesizer screen" page divides a window between the
 * synthesizer's screen (above) and the button-field (below). The rule reads
 * the window's own size and the height the screen needs when fitted to the
 * window's width, so it follows folding, unfolding and rotation and names no
 * device. The screen takes the height it needs and no more, up to its
 * largest share; the button-field takes everything below it, and never less
 * than its smallest share. A taller screen is scrolled or moved in its panel.
 */
internal object SynthScreenSplit {
    /** A window taller than this many times its width is narrow: a folded or ordinary phone held upright (about 2 to 2.3), not an upright tablet (1.33 to 1.6). */
    const val NarrowTallness = 1.75f
    /** On a narrow window the button-field keeps at least this share of the height, a strip for trying the sound. */
    const val NarrowFieldShare = 0.25f
    /** On a wide or near-square window the button-field keeps at least this share of the height, beside a live screen above. */
    const val WideFieldShare = 0.5f

    fun isNarrow(widthPx: Int, heightPx: Int): Boolean = heightPx > widthPx * NarrowTallness

    /** The button-field's smallest height on this window. */
    fun smallestFieldHeightPx(widthPx: Int, heightPx: Int): Int {
        if (widthPx <= 0 || heightPx <= 0) return 0
        val share = if (isNarrow(widthPx, heightPx)) NarrowFieldShare else WideFieldShare
        return (heightPx * share).roundToInt()
    }

    /**
     * The button-field's height. [screenNeedsPx] is the height the panel of
     * the synthesizer's screen needs (its heading and the screen fitted to
     * the width); null while that is not known, when the button-field has its
     * smallest share.
     */
    fun fieldHeightPx(widthPx: Int, heightPx: Int, screenNeedsPx: Int? = null): Int {
        val smallest = smallestFieldHeightPx(widthPx, heightPx)
        if (screenNeedsPx == null || heightPx <= 0) return smallest
        return maxOf(smallest, heightPx - screenNeedsPx.coerceAtLeast(0))
    }

    /** The height the screen needs, kept at [previous] when [now] differs from it by less than 2 pixels: a rounding difference moves nothing. */
    fun stableNeeds(previous: Int?, now: Int?): Int? = if (previous != null && now != null && kotlin.math.abs(previous - now) < 2) previous else now

    /** Whether the window's root view changed size: a change of the window itself. */
    fun windowResized(oldWidth: Int, oldHeight: Int, width: Int, height: Int): Boolean =
        oldWidth > 0 && oldHeight > 0 && (oldWidth != width || oldHeight != height)

    /** Which notice shows above a live screen: while it is asked for, until it is laid out, and once the page has stopped following its size. */
    enum class Notice { Asking, Waiting, Stopped }

    fun notice(asking: Boolean, laidOut: Boolean, stopped: Boolean): Notice? = when {
        asking -> Notice.Asking
        stopped -> Notice.Stopped
        !laidOut -> Notice.Waiting
        else -> null
    }

    /**
     * The panel's height for the synthesizer's screen: the window's height less the button-field's, the heading's and
     * a notice slot's when a notice shows. The page lays itself out by the same parts.
     */
    fun panelHeightPx(widthPx: Int, heightPx: Int, headingPx: Int, noticeSlotPx: Int, screenNeedsPx: Int?, notice: Notice?): Int =
        heightPx - fieldHeightPx(widthPx, heightPx, screenNeedsPx) - headingPx - (if (notice != null) noticeSlotPx else 0)

    /** The height a screen of [contentWidth] by [contentHeight] needs when fitted to [widthPx], rounded up so that no row of it is cut. */
    fun fittedHeightPx(widthPx: Int, contentWidth: Int, contentHeight: Int): Int =
        if (contentWidth <= 0) 0 else ((contentHeight.toLong() * widthPx + contentWidth - 1) / contentWidth).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}

/**
 * What part of a synthesizer's screen the panel shows. The plug-in lays its
 * screen out at its own size ([contentWidth] by [contentHeight] of its
 * pixels), the size it prefers or chose, which sets the screen's shape. The
 * screen was drawn for a desktop, so the panel starts with it fitted to the
 * panel's width ([zoom] 1); a jammist enlarges it up to [MaxZoom] times that
 * and moves it. [scrollX] and [scrollY] are in the panel's pixels of the
 * enlarged screen.
 *
 * [drawnWidth] by [drawnHeight] is the size the plug-in draws its screen at
 * now: its own size, or the size it was asked to redraw at (see
 * [SynthScreenRedraw]). The view is scaled from the
 * drawn size to the size shown, so a screen redrawn at the size shown is
 * shown at its own pixels, and one drawn at its own size is enlarged as a
 * picture. Pure arithmetic, kept apart from Android so that it is tested on
 * its own.
 */
internal data class SynthScreenViewport(
    val panelWidth: Int,
    val panelHeight: Int,
    val contentWidth: Int,
    val contentHeight: Int,
    val zoom: Float = 1f,
    val scrollX: Float = 0f,
    val scrollY: Float = 0f,
    val drawnWidth: Int = contentWidth,
    val drawnHeight: Int = contentHeight,
) {
    /** The size, in panel pixels, the whole screen is shown at. */
    val shownWidth: Int get() = (panelWidth * zoom).roundToInt()
    val shownHeight: Int get() = if (contentWidth <= 0) 0 else (contentHeight.toDouble() * panelWidth * zoom / contentWidth).roundToInt()

    /** Panel pixels per pixel the plug-in draws. */
    val scale: Float get() = if (drawnWidth <= 0) 1f else shownWidth.toFloat() / drawnWidth

    /** The part of the panel the screen fills: never more than the panel, never more than the screen. */
    val viewportWidth: Int get() = minOf(panelWidth, shownWidth)
    val viewportHeight: Int get() = minOf(panelHeight, shownHeight)

    /**
     * The part shown and where it starts, in the pixels the plug-in draws:
     * what the plug-in app is told. Rounded down, so that the shown part,
     * scaled, never reaches past the panel onto the button-field.
     */
    val contentViewportWidth: Int
        get() = if (drawnWidth * scale <= panelWidth + 1e-3f) drawnWidth else minOf(drawnWidth, kotlin.math.floor(viewportWidth / scale + 1e-3f).toInt())
    val contentViewportHeight: Int
        get() = if (drawnHeight * scale <= panelHeight + 1e-3f) drawnHeight else minOf(drawnHeight, kotlin.math.floor(viewportHeight / scale + 1e-3f).toInt())
    val contentScrollX: Int get() = minOf((scrollX / scale).roundToInt(), drawnWidth - contentViewportWidth).coerceAtLeast(0)
    val contentScrollY: Int get() = minOf((scrollY / scale).roundToInt(), drawnHeight - contentViewportHeight).coerceAtLeast(0)

    /** The same view of a screen the plug-in draws at [drawn]. */
    fun drawnAt(drawn: PixelSize): SynthScreenViewport = copy(drawnWidth = drawn.width, drawnHeight = drawn.height)

    /** Enlarges or shrinks by [factor] about the point ([focusX], [focusY]) of the panel, and moves by ([panX], [panY]). */
    fun transformed(factor: Float, focusX: Float, focusY: Float, panX: Float, panY: Float): SynthScreenViewport {
        val newZoom = (zoom * factor).coerceIn(1f, MaxZoom)
        val applied = newZoom / zoom
        return copy(
            zoom = newZoom,
            scrollX = (scrollX + focusX) * applied - focusX - panX,
            scrollY = (scrollY + focusY) * applied - focusY - panY,
        ).clamped()
    }

    fun clamped(): SynthScreenViewport = copy(
        scrollX = scrollX.coerceIn(0f, maxOf(0, shownWidth - viewportWidth).toFloat()),
        scrollY = scrollY.coerceIn(0f, maxOf(0, shownHeight - viewportHeight).toFloat()),
    )

    /** The same zoom, and the same place in the screen, in a panel of [width] by [height]. */
    fun inPanel(width: Int, height: Int): SynthScreenViewport {
        val ratio = if (panelWidth > 0) width.toFloat() / panelWidth else 1f
        return copy(panelWidth = width, panelHeight = height, scrollX = scrollX * ratio, scrollY = scrollY * ratio).clamped()
    }

    /** Fitted to the panel's width again, at the top. */
    fun fitted(): SynthScreenViewport = copy(zoom = 1f, scrollX = 0f, scrollY = 0f)

    companion object {
        const val MaxZoom = 4f
    }
}

/**
 * The whole exchange between the "Synthesizer screen" page and the plug-in
 * app about the size of its screen, as one state machine. Each event (the
 * page opening with the app's preferred size, a reply, the jammist's pinch
 * or drag, the view standing still, "Sharp" turned on or off, the panel's
 * size changing, a timer this machine asked for running out) may send the
 * plug-in one message through its [Outbox], and returns an [Output]: a timer
 * to start, or a failure to show.
 *
 * The machine decides what to say; it does not decide how often. Every
 * message goes through the [Outbox] to the page's one gate
 * (`ScreenMessageGate`, in aap-host), at the place where it is handed to the
 * other app: a message the gate refuses is not sent, and [told] stays what
 * it was. The gate also says when the page has [stopped].
 *
 * - [told] is the content size the plug-in has last been told. A message
 *   that only moves or resizes the view states it; an ask states a new one.
 * - A reply while an ask is outstanding is its answer, whatever its size: the
 *   view is scaled from it and the next message states it; a size asked for
 *   and answered with another size is not asked again. With no ask
 *   outstanding, a reply of the size drawn now, or of the size last told,
 *   changes nothing; a reply of another size is the plug-in's own choice (for
 *   example the jammist's choice of zoom in the app's own menu): its own size
 *   becomes that size, the jammist's zoom and place are kept, and it is
 *   restated, because the plug-in keeps showing the part it was last told in
 *   the pixels it was told. An ask that timed out is remembered (at most
 *   [TimedOutAsks], each used once): a later reply of exactly its size is that
 *   late answer, not an own size.
 * - Once the page has stopped, it asks for nothing: a jammist's touch only
 *   states the plug-in's own size again, with its credit. A reply changes
 *   only the size the view is scaled from, so the jammist's touches land on
 *   what is seen; it changes neither the own size nor anything the page's
 *   layout follows, so no layout change can follow a reply.
 * - With "Sharp" on, after the first layout of a connection and after an own
 *   choice, the plug-in is asked for the size wanted if it differs.
 * - Nothing below the plug-in's own size is asked for, nothing beyond
 *   [SynthScreenLimit.mayAsk], and nothing when its own size is already
 *   beyond it. A size below 1 or over [SynthScreenLimit.MaxSidePx] on a side
 *   fails the screen; a preferred size of 0 by 0 (the plug-in states none) is
 *   taken as [FallbackSize].
 *
 * Pure state, used on the main thread alone and tested on its own.
 */
internal class SynthScreenExchange(sharp: Boolean, private val outbox: Outbox) {
    /** Where the machine's messages go: the page's one gate, then the plug-in app. */
    interface Outbox {
        /** Sends [tell], for [cause]: sent, kept to send with the connection or when the screen arrives, or refused. */
        fun send(tell: Tell, cause: String): Delivery
        /** Whether the gate has stopped the page. */
        val stopped: Boolean
    }

    enum class Delivery { Sent, Kept, Refused }

    /** One message to the plug-in: show [viewportWidth] by [viewportHeight] from ([scrollX], [scrollY]) of a screen laid out at [contentWidth] by [contentHeight]. */
    data class Tell(val viewportWidth: Int, val viewportHeight: Int, val contentWidth: Int, val contentHeight: Int, val scrollX: Int, val scrollY: Int) {
        val content: PixelSize get() = PixelSize(contentWidth, contentHeight)
    }

    /** A timer to start; when it runs out the page calls [timerRanOut] with [id]. */
    data class Timer(val id: Int, val millis: Long)

    data class Output(val timer: Timer? = null, val failure: String? = null)

    var sharp by mutableStateOf(sharp)
        private set
    var gaveUp by mutableStateOf(false)
        private set
    /** Whether the gate has stopped the page; read after every message. */
    var stopped by mutableStateOf(false)
        private set
    var failure by mutableStateOf<String?>(null)
        private set
    /** The plug-in's own size; null before it states one. Once [stopped], no reply changes it. */
    var natural by mutableStateOf<PixelSize?>(null)
        private set
    /** The size the plug-in draws at, from its last reply; null before its first on this connection. */
    var drawn by mutableStateOf<PixelSize?>(null)
        private set
    /** The part of the screen the jammist has fitted, moved to and enlarged, with the plug-in's own size. */
    var view by mutableStateOf<SynthScreenViewport?>(null)
        private set
    /** The content size the plug-in has last been told on this connection. */
    var told: PixelSize? = null
        private set
    /** The size asked for and not yet answered. */
    var asked: PixelSize? = null
        private set

    private var askId = 0
    private var answeredOtherwise: PixelSize? = null
    private var viewMovedWhileAsking = false
    private var panelWidth = 0
    private var panelHeight = 0
    private val timedOut = ArrayDeque<PixelSize>()
    private var now = 0L
    /** The size told before the last message that changed it, and when: a reply of it soon after was made before that message reached the app. */
    private var inFlight: Pair<PixelSize, Long>? = null

    /** The view as it is shown: scaled from the size the plug-in draws at to the size shown. */
    val shown: SynthScreenViewport?
        get() {
            val v = view ?: return null
            val own = natural ?: return null
            return v.drawnAt(drawn ?: told ?: own)
        }

    // Events.

    /** The page opened, or the screen was asked for again; the plug-in prefers [width] by [height]. */
    fun opened(width: Int, height: Int, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        val size = if (width == 0 && height == 0) FallbackSize else PixelSize(width, height)
        if (!SynthScreenLimit.admits(size.width, size.height)) return fail(size)
        told = null
        drawn = null
        asked = null
        timedOut.clear()
        viewMovedWhileAsking = false
        answeredOtherwise = null
        if (natural == null || !stopped) natural = size
        view = fittedOrKept(view)
        tellAt(natural!!, "opened")
        return Output()
    }

    /** The panel is now [width] by [height]. */
    fun panelChanged(width: Int, height: Int, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        panelWidth = width
        panelHeight = height
        view = fittedOrKept(view)
        if (told == null) {
            natural?.let { tellAt(it, "panel") }
            return Output()
        }
        return oneMessage("panel")
    }

    /** The jammist pinched or dragged the screen to [moved]. */
    fun moved(moved: SynthScreenViewport, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        view = moved
        if (asked != null) {
            viewMovedWhileAsking = true
            return Output()
        }
        // Once stopped, the first message of a touch already states the plug-in's own size.
        tellAt((if (stopped) natural else told) ?: return Output(), "touch")
        return Output()
    }

    /** The view has stood still since the jammist's last pinch or drag. */
    fun settled(nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        return if (asked == null && needsAsk()) ask(wanted()!!, "still") else Output()
    }

    /** The jammist turned "Sharp" [on] or off. */
    fun sharpTurned(on: Boolean, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        if (gaveUp || stopped) return Output()
        sharp = on
        return if (asked == null && needsAsk()) ask(wanted()!!, "sharp") else Output()
    }

    /** The plug-in states it laid its screen out at [width] by [height]. */
    fun replied(width: Int, height: Int, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        val size = PixelSize(width, height)
        if (!SynthScreenLimit.admits(width, height)) return fail(size)
        val first = drawn == null
        if (timedOut.remove(size)) {
            drawn = size
            return Output()
        }
        if (asked != null) {
            answeredOtherwise = if (size != asked) asked else null
            asked = null
            drawn = size
            told = size
            val moved = viewMovedWhileAsking
            viewMovedWhileAsking = false
            if (stopped || (!moved && !needsAsk())) return Output()
            return oneMessage("answer")
        }
        if (size == drawn) return Output()
        val stale = inFlight
        if (stale != null && stale.first == size && now - stale.second < InFlightMillis) {
            // Laid out before the page's last message reached the app (the app's own size, then the size it was told
            // before, a few milliseconds apart): that message will settle it.
            inFlight = null
            return Output()
        }
        if (size == told || stopped) {
            // Laid out at the size it was told; or, once the page has stopped, whatever it drew: the view is scaled from it.
            drawn = size
            return if (first && !stopped && needsAsk()) ask(wanted()!!, "first layout") else Output()
        }
        // Its own choice: the new own size, the jammist's zoom and place kept, restated (and asked for, with "Sharp").
        natural = size
        drawn = size
        answeredOtherwise = null
        view = fittedOrKept(view)
        // Restated at its own size; with "Sharp", asked for the size shown when that is larger.
        val target = wanted()
        return if (drawn != null && target != null && target != size && target != answeredOtherwise) ask(target, "own size") else {
            tellAt(size, "own size")
            Output()
        }
    }

    /** The timer [id] ran out. */
    fun timerRanOut(id: Int, nowMillis: Long): Output {
        now = nowMillis
        refreshStopped()
        val waiting = asked
        if (id != askId || waiting == null) return Output()
        asked = null
        timedOut.addLast(waiting)
        while (timedOut.size > TimedOutAsks) timedOut.removeFirst()
        gaveUp = true
        sharp = false
        val own = natural ?: return Output()
        if (told != own) tellAt(own, "no reply")
        return Output()
    }

    /** The screen failed or was lost: nothing is waited for. */
    fun ended() {
        asked = null
    }

    // Decisions.

    /** The size to have the plug-in draw at for the view: the size shown within the bounds, never less than its own size; its own size when not [sharp] or [stopped]. */
    fun wanted(): PixelSize? {
        val own = natural ?: return null
        val v = view ?: return own
        if (!sharp || stopped || !SynthScreenLimit.mayAsk(own) || v.shownWidth <= own.width) return own
        val bounded = SynthScreenLimit.drawnSize(v.shownWidth, v.shownHeight) ?: return own
        return if (bounded.width <= own.width) own else bounded
    }

    private fun fittedOrKept(before: SynthScreenViewport?): SynthScreenViewport? {
        val own = natural ?: return before
        if (panelWidth <= 0 || panelHeight <= 0) return before
        if (before == null) return SynthScreenViewport(panelWidth, panelHeight, own.width, own.height)
        // The jammist's zoom and place in the panel's pixels are kept; the shape is the own size's.
        return before.copy(contentWidth = own.width, contentHeight = own.height).inPanel(panelWidth, panelHeight)
    }

    /** Whether the size wanted is one the plug-in has not been told, nor asked for and answered with another size. */
    private fun needsAsk(): Boolean {
        val target = wanted() ?: return false
        return drawn != null && target != told && target != answeredOtherwise
    }

    private fun oneMessage(cause: String): Output {
        if (asked == null && needsAsk()) return ask(wanted()!!, cause)
        tellAt(told ?: return Output(), cause)
        return Output()
    }

    private fun tellAt(size: PixelSize, cause: String): Boolean {
        val v = view ?: return false
        val at = v.drawnAt(size)
        val delivery = outbox.send(Tell(at.contentViewportWidth, at.contentViewportHeight, size.width, size.height, at.contentScrollX, at.contentScrollY), cause)
        val sent = delivery != Delivery.Refused
        if (sent) {
            val before = told
            // Only a message that left can have a reply made before it reached the app.
            if (delivery == Delivery.Sent && before != null && before != size) inFlight = before to now
            told = size
        }
        refreshStopped()
        return sent
    }

    private fun ask(target: PixelSize, cause: String): Output {
        // A stopped page asks nothing: it only states the plug-in's own size, with the jammist's credit.
        if (stopped) {
            tellAt(target, cause)
            return Output()
        }
        if (!tellAt(target, "$cause, ask")) return Output()
        asked = target
        askId++
        return Output(timer = Timer(askId, WaitMillis))
    }

    private fun refreshStopped() {
        if (outbox.stopped && !stopped) {
            stopped = true
            sharp = false
            asked = null
        }
    }

    private fun fail(size: PixelSize): Output {
        asked = null
        failure = "a screen of ${size.width} by ${size.height} pixels, and MeloPresto Jammer shows screens of 1 to ${SynthScreenLimit.MaxSidePx} pixels on a side"
        return Output(failure = failure)
    }

    companion object {
        /** How long a plug-in app is given to answer a size asked for. */
        const val WaitMillis = 2_000L
        /** How soon after a message changing the size told a reply of the size told before is taken as made before the app had it. */
        const val InFlightMillis = 250L
        /** How many asks that timed out are remembered, each for one late answer. */
        const val TimedOutAsks = 4
        /** The size a plug-in that states no preferred size (0 by 0) is laid out at: a desktop screen. */
        val FallbackSize = PixelSize(1200, 800)
    }
}

/**
 * The frame that holds the synthesizer's screen in its panel. It sizes the
 * screen's view in the same layout pass as the panel, never larger than the
 * panel (in panel pixels, after the view's scale), even in the frame before
 * the page has told the view the panel's new size. Android places and crops
 * the plug-in's surface, and the touches its window takes, to this view.
 */
internal class SynthScreenFrame(context: android.content.Context) : FrameLayout(context) {
    init {
        clipChildren = true
        clipToPadding = true
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width = MeasureSpec.getSize(widthMeasureSpec)
        val height = MeasureSpec.getSize(heightMeasureSpec)
        setMeasuredDimension(width, height)
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            val params = child.layoutParams
            val (w, h) = childSize(params.width, params.height, width, height, child.scaleX)
            child.measure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY))
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            child.layout(0, 0, child.measuredWidth, child.measuredHeight)
        }
    }

    companion object {
        /** The size of a view asked to be [width] by [height] and scaled by [scale], in a panel of [panelWidth] by [panelHeight]: never past the panel. */
        fun childSize(width: Int, height: Int, panelWidth: Int, panelHeight: Int, scale: Float): Pair<Int, Int> {
            val s = if (scale > 0f) scale else 1f
            val maxW = kotlin.math.floor(panelWidth / s + 1e-3f).toInt().coerceAtLeast(0)
            val maxH = kotlin.math.floor(panelHeight / s + 1e-3f).toInt().coerceAtLeast(0)
            return Pair(width.coerceIn(0, maxW), height.coerceIn(0, maxH))
        }
    }
}

/**
 * What the page says about the screen. A failed or lost screen stays so until
 * the jammist opens the page again: a reply that comes later, even in the same
 * turn of the main loop, cannot show it again. [close] closes the screen, at
 * once, when it fails.
 */
internal class SynthScreenStatus(private val close: () -> Unit) {
    sealed interface State {
        data object Asking : State
        data object Shown : State
        data class Failed(val reason: String) : State
        data object Lost : State
    }

    var state by mutableStateOf<State>(State.Asking)
        private set

    val ended: Boolean get() = state is State.Failed || state is State.Lost

    fun asking() {
        if (!ended) state = State.Asking
    }

    fun shown() {
        if (!ended) state = State.Shown
    }

    fun fail(reason: String) {
        if (ended) return
        state = State.Failed(reason)
        close()
    }

    fun lost() {
        if (!ended) state = State.Lost
    }
}

/**
 * The "Synthesizer screen" page: the chosen hosted synthesizer's own screen
 * above a live button-field. The screen's connection is opened while the
 * page shows an instance that sounds, and closed when the page is left,
 * when the synthesizer changes, when the app leaves the foreground and when
 * the synthesizer app stops ([JammerOutputs] closes it before the instance
 * it belongs to). Every screen call is made on the main thread, and every
 * answer from the plug-in app arrives on it; none of them waits, and none
 * of them calls the plug-in instance, whose one owning thread
 * is unchanged.
 */
@Composable
internal fun SynthScreenPage(outputs: JammerOutputs?, audioEngine: JammerAudioEngine?, onShiftModeChanged: (Boolean) -> Unit = {}, onHome: () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val density = LocalDensity.current
        val widthPx = with(density) { maxWidth.roundToPx() }
        val heightPx = with(density) { maxHeight.roundToPx() }
        // The height the synthesizer's screen needs, fitted to the width; null while no screen is shown.
        var screenNeeds by remember { mutableStateOf<Int?>(null) }
        val fieldHeight = with(density) { SynthScreenSplit.fieldHeightPx(widthPx, heightPx, screenNeeds).toDp() }
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f).fillMaxWidth().background(PanelBackground)) {
                SynthScreenPanel(outputs) { screenNeeds = it }
            }
            Box(Modifier.fillMaxWidth().height(fieldHeight)) {
                JammerScaffoldField(audioEngine = audioEngine, onShiftModeChanged = onShiftModeChanged, onHome = onHome)
            }
        }
    }
}

@Composable
private fun SynthScreenPanel(outputs: JammerOutputs?, needs: (Int?) -> Unit) {
    if (outputs == null) {
        PageMessage("The sound engine could not start, so no synthesizer plays.")
        return
    }
    val synth = outputs.synthState
    val address = outputs.synthScreenAddress
    val connected = AapSynthScreen.deviceCanShowScreens() && outputs.chosenSynthHasScreen && address != null
    LaunchedEffect(connected) { if (!connected) needs(null) }
    Column(Modifier.fillMaxSize()) {
        when {
            !AapSynthScreen.deviceCanShowScreens() ->
                PageMessage("This device runs an Android older than 11, so a synthesizer's own screen cannot be shown here. ${synth.status}")
            !outputs.chosenSynthHasScreen ->
                PageMessage("${synth.chosenName} has no screen of its own. ${synth.status}")
            address == null ->
                PageMessage(listOfNotNull(synth.notice, synth.status).joinToString(" "))
            else -> key(address) { ConnectedScreen(outputs, address, synth.chosenName, needs) }
        }
    }
}

@Composable
private fun ConnectedScreen(outputs: JammerOutputs, address: SynthScreenAddress, name: String, needs: (Int?) -> Unit) {
    val context = LocalContext.current
    // The screen asked for now; the status closes it when it fails.
    var current by remember { mutableStateOf<AapSynthScreen?>(null) }
    val status = remember { SynthScreenStatus(close = { current?.close() }) }
    val state = status.state
    var panel by remember { mutableStateOf(IntSize.Zero) }
    var moving by remember { mutableStateOf(false) }
    var headingHeight by remember { mutableStateOf(0) }
    // Whether the plug-in has laid its screen out since it was shown: a screen not laid out within a while is asked for again.
    var laidOut by remember { mutableStateOf(false) }
    // How many times the screen has been asked for again because it was not drawn.
    var attempt by remember { mutableStateOf(0) }
    // How many times it has been asked for again because the window moved to another display.
    var moves by remember { mutableStateOf(0) }
    // Whether the plug-in app is asked to redraw its screen at the size shown, the jammist's choice for this synthesizer app.
    val sharpChoice = remember(address.packageName, address.pluginId) { SynthScreenSharpChoice.of(context, address.packageName, address.pluginId) }
    // Whether the screen now asked for was asked for again by the page itself (it was not laid out), which is not input:
    // the page being opened and a move to another display give the new screen its connection token.
    var retrying by remember { mutableStateOf(false) }
    fun retry() {
        retrying = true
        attempt += 1
        laidOut = false
        status.asking()
    }
    // The page's one count of messages about the screen (aap-host's ScreenMessageGate): every viewport message and
    // connection takes a permit from it where it is handed to the other app. Credits come only from real input below.
    val gate = remember(address) { ScreenMessageGate() }
    fun input() = gate.grantCredit(android.os.SystemClock.uptimeMillis())
    // A touch on the move layer, and "Fit to width", are input for their own message and for the view standing still
    // after them (150 ms later): two credits, which is all the gate holds, each for a second.
    fun touchInput() {
        input()
        input()
    }
    // The whole exchange with the plug-in app about the size of its screen. It lasts for the page: across a screen asked
    // for again and a move to another display.
    val exchange = remember(address) {
        SynthScreenExchange(sharp = sharpChoice.sharp, outbox = object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery =
                when (current?.tell(tell.viewportWidth, tell.viewportHeight, tell.contentWidth, tell.contentHeight, tell.scrollX, tell.scrollY, cause)) {
                    AapSynthScreen.SENT -> SynthScreenExchange.Delivery.Sent
                    AapSynthScreen.KEPT -> SynthScreenExchange.Delivery.Kept
                    else -> SynthScreenExchange.Delivery.Refused
                }
            override val stopped: Boolean get() = gate.isStopped
        })
    }
    val scope = rememberCoroutineScope()
    // The jammist's pinches, drags and fits, counted, so that the view standing still is an event.
    var touches by remember { mutableStateOf(0) }
    // Carries out what the exchange returns besides its messages, which it sends through the gate itself.
    fun run(output: SynthScreenExchange.Output) {
        output.failure?.let { status.fail("$name states $it") }
        output.timer?.let { timer ->
            val wait = debugSynthScreenWaitMillis(context) ?: timer.millis
            scope.launch {
                delay(wait)
                run(exchange.timerRanOut(timer.id, android.os.SystemClock.uptimeMillis()))
            }
        }
    }
    // Real input: a change of the window's own size, read from the window's root view, which fills the window: only the
    // window, never a reply or the page's own layout, changes its size. The same on every Android level.
    val hostRoot = LocalView.current.rootView
    DisposableEffect(hostRoot) {
        val listener = android.view.View.OnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            if (SynthScreenSplit.windowResized(oldRight - oldLeft, oldBottom - oldTop, right - left, bottom - top)) input()
        }
        hostRoot.addOnLayoutChangeListener(listener)
        onDispose { hostRoot.removeOnLayoutChangeListener(listener) }
    }
    val screen = remember(address, attempt, moves) {
        AapSynthScreen(context, address.packageName, address.pluginId, address.instanceId, gate, !retrying, object : AapSynthScreen.Listener {
            override fun onPreferredSize(width: Int, height: Int) {
                Log.i(SynthScreenLogTag, "preferred size ${width}x$height")
                run(exchange.opened(width, height, android.os.SystemClock.uptimeMillis()))
            }

            override fun onShown() {
                status.shown()
            }

            override fun onContentSize(width: Int, height: Int) {
                Log.i(SynthScreenLogTag, "content size ${width}x$height")
                laidOut = true
                run(exchange.replied(width, height, android.os.SystemClock.uptimeMillis()))
            }

            override fun onFailed(reason: String) {
                status.fail(reason)
            }

            override fun onLost() {
                status.lost()
            }
        })
    }
    DisposableEffect(screen) {
        current = screen
        if (outputs.showSynthScreen(screen, address)) screen.start()
        onDispose { outputs.hideSynthScreen(screen) }
    }
    // The plug-in app draws for the display it was told; when the window moves to another display, the screen is asked for again there.
    val hostView = LocalView.current
    DisposableEffect(screen, hostView) {
        val displays = context.getSystemService(DisplayManager::class.java)
        val listener = object : DisplayManager.DisplayListener {
            override fun onDisplayAdded(displayId: Int) = check()
            override fun onDisplayRemoved(displayId: Int) = check()
            override fun onDisplayChanged(displayId: Int) = check()
            var handled = false
            fun check() {
                val now = hostView.display?.displayId ?: return
                val asked = screen.displayId()
                if (!handled && !status.ended && asked >= 0 && now != asked) {
                    handled = true
                    Log.i(SynthScreenLogTag, "the window moved from display $asked to display $now; asking for the screen again")
                    laidOut = false
                    status.asking()
                    retrying = false
                    moves += 1
                }
            }
        }
        displays?.registerDisplayListener(listener, android.os.Handler(android.os.Looper.getMainLooper()))
        onDispose { displays?.unregisterDisplayListener(listener) }
    }
    LaunchedEffect(screen, state) {
        if (state == SynthScreenStatus.State.Asking) {
            delay(ShowWaitMillis)
            if (status.state == SynthScreenStatus.State.Asking) status.fail("$name did not send its screen within ${ShowWaitMillis / 1000} seconds")
        }
    }
    // A window change: the panel's new size goes to the exchange.
    LaunchedEffect(panel) {
        if (panel.width > 0 && panel.height > 0) run(exchange.panelChanged(panel.width, panel.height, android.os.SystemClock.uptimeMillis()))
    }
    // The view standing still a moment after the jammist's last touch: an event of its own.
    LaunchedEffect(touches) {
        if (touches == 0) return@LaunchedEffect
        delay(RedrawSettleMillis)
        run(exchange.settled(android.os.SystemClock.uptimeMillis()))
    }
    // The view shows the screen at the size the plug-in draws it now, scaled to the size shown; this tells the plug-in
    // nothing.
    LaunchedEffect(screen, exchange.shown) {
        val shown = exchange.shown ?: return@LaunchedEffect
        screen.showView(shown.contentViewportWidth, shown.contentViewportHeight, shown.scale)
    }
    LaunchedEffect(state) {
        if (status.ended) exchange.ended()
    }
    LaunchedEffect(exchange.stopped) {
        if (exchange.stopped) Log.w(SynthScreenLogTag, "$name: ${ScreenMessageGate.BUDGET_MESSAGES} messages not prompted by the jammist within ${ScreenMessageGate.BUDGET_WINDOW_MILLIS} ms; the page has stopped following its size")
    }
    // The height the page gives the screen: its heading and the screen fitted to the width.
    // The height the page gives the screen; a change of a pixel or two (an own size of the same shape) moves nothing.
    var lastNeeds by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(state, laidOut, exchange.natural, panel.width, headingHeight) {
        val content = exchange.natural
        val now = if (state == SynthScreenStatus.State.Shown && laidOut && content != null && panel.width > 0) headingHeight + SynthScreenSplit.fittedHeightPx(panel.width, content.width, content.height) else null
        lastNeeds = SynthScreenSplit.stableNeeds(lastNeeds, now)
        needs(lastNeeds)
    }
    // A screen that arrived but was not laid out is asked for again, once; then the page says so.
    LaunchedEffect(state, laidOut, attempt) {
        if (state != SynthScreenStatus.State.Shown || laidOut) return@LaunchedEffect
        delay(LayoutWaitMillis)
        if (laidOut || state != SynthScreenStatus.State.Shown) return@LaunchedEffect
        Log.w(SynthScreenLogTag, "$name sent its screen but did not lay it out within ${LayoutWaitMillis} ms (attempt $attempt)")
        if (attempt < 1) retry() else status.fail("$name sent its screen but did not draw it, after asking twice")
    }

    // One line, however narrow the window: a heading that changed height would change the panel and fit the screen again.
    Row(Modifier.fillMaxWidth().onSizeChanged { headingHeight = it.height }.padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(name, color = PageText, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        val ready = state == SynthScreenStatus.State.Shown && laidOut
        // "Sharp zoom": whether the synthesizer app is asked to redraw its screen at the size shown. "no reply" when it did not answer.
        HeadingButton(
            when {
                exchange.stopped -> "Sharp: stopped"
                exchange.gaveUp -> "Sharp: no reply"
                exchange.sharp -> "Sharp: on"
                else -> "Sharp: off"
            },
            enabled = ready && !exchange.gaveUp && !exchange.stopped,
        ) {
            input()
            run(exchange.sharpTurned(!exchange.sharp, android.os.SystemClock.uptimeMillis()))
            sharpChoice.sharp = exchange.sharp
        }
        Spacer(Modifier.width(6.dp))
        HeadingButton(if (moving) "Done" else "Move and zoom", enabled = ready) { moving = !moving }
        Spacer(Modifier.width(6.dp))
        HeadingButton("Fit to width", enabled = ready) {
            touchInput()
            exchange.view?.let { run(exchange.moved(it.fitted(), android.os.SystemClock.uptimeMillis())) }
            touches += 1
        }
    }
    when (val shown = state) {
        is SynthScreenStatus.State.Failed -> PageMessage(
            when (shown.reason) {
                AapSynthScreen.TOO_MANY_SCREENS -> "$name kept sending new screens, so MeloPresto Jammer closed its screen. $StartsAfresh"
                AapSynthScreen.STOPPED -> "The size of $name's screen changed too many times in a few seconds, so MeloPresto Jammer stopped following it. $StartsAfresh"
                else -> "$name's screen cannot be shown: ${shown.reason}. $name still plays; choose its presets on the menu."
            },
        )
        SynthScreenStatus.State.Lost -> PageMessage("$name stopped, so its screen is gone.")
        else -> SynthScreenSplit.notice(asking = state == SynthScreenStatus.State.Asking, laidOut = laidOut, stopped = exchange.stopped)?.let { notice ->
            // Every notice above a live screen takes the same height, so a change of wording moves nothing.
            Box(Modifier.fillMaxWidth().height(NoticeSlotHeight).padding(horizontal = 16.dp, vertical = 4.dp)) {
                Text(
                    when (notice) {
                        SynthScreenSplit.Notice.Asking -> "Asking $name for its screen."
                        SynthScreenSplit.Notice.Waiting -> "Waiting for $name to draw its screen."
                        SynthScreenSplit.Notice.Stopped -> "The size of $name's screen changed too many times in a few seconds, so MeloPresto Jammer stopped following it. $StartsAfresh"
                    },
                    color = PageNotice, fontSize = 14.sp, maxLines = 3, overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
    Box(Modifier.fillMaxSize().clipToBounds().onSizeChanged { panel = it }) {
        key(screen) { AndroidView(
            factory = { viewContext ->
                // The plug-in's view is held in a frame that clips it to the panel, so that it never covers the button-field.
                SynthScreenFrame(viewContext).apply {
                    debugWatchSynthScreenFrame(this)
                    val view = screen.view()
                    (view.parent as? ViewGroup)?.removeView(view)
                    addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                }
            },
            modifier = Modifier.fillMaxSize(),
        ) }
        if (moving) {
            // A window above the plug-in's screen takes the jammist's pinch and drag; the screen beneath gets none of them.
            val density = LocalDensity.current
            Popup(properties = PopupProperties(focusable = false, clippingEnabled = false)) {
                Box(
                    Modifier
                        .size(with(density) { panel.width.toDp() }, with(density) { panel.height.toDp() })
                        .background(MoveOverlay)
                        .pointerInput(Unit) {
                            detectTransformGestures { centroid, pan, zoom, _ ->
                                touchInput()
                                exchange.view?.let { run(exchange.moved(it.transformed(zoom, centroid.x, centroid.y, pan.x, pan.y), android.os.SystemClock.uptimeMillis())) }
                                touches += 1
                            }
                        },
                )
            }
        }
    }
}

@Composable
private fun HeadingButton(label: String, enabled: Boolean, onClick: () -> Unit) {
    Button(onClick = onClick, enabled = enabled, contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp)) {
        Text(label, maxLines = 1, softWrap = false)
    }
}

@Composable
private fun PageMessage(text: String) {
    Text(text, color = PageNotice, fontSize = 16.sp, modifier = Modifier.padding(16.dp))
}

/** How long a plug-in app is given to send its screen before the page says it did not. */
private const val ShowWaitMillis = 10_000L

/** How long a plug-in app is given to lay out a screen it has sent before the screen is asked for again. */
private const val LayoutWaitMillis = 4_000L

/** The last sentence of every notice that the page has stopped or closed the screen. */
private const val StartsAfresh = "Opening this page again starts afresh."

/** The height every notice above a live screen takes. */
private val NoticeSlotHeight = 64.dp

/** How long the view must stay still before the plug-in is asked to redraw at the size shown: a pinch still moving asks nothing. */
private const val RedrawSettleMillis = 150L

/**
 * The jammist's choice of "Sharp" for one plug-in in one build of a
 * synthesizer app, kept on the device by the app's package name, the
 * plug-in's identifier and the app's version code: redrawing is a property
 * of each plug-in, and one app may hold several. Off
 * until the jammist turns it on: the plug-in app's replies cannot tell a
 * screen redrawn larger from one drawn at its own size in a corner of a
 * larger layout, and MeloPresto Jammer cannot read back what the app drew,
 * so no screen is shown wrong at first sight; the jammist, who sees the
 * screen, turns it on. A new build of the app starts off again.
 */
internal class SynthScreenSharpChoice(private val store: Store, packageName: String, pluginId: String, versionCode: Long) {
    /** Where the choice is kept: the device's preferences, or a test's stand-in. */
    interface Store {
        fun get(key: String): Boolean?
        fun put(key: String, value: Boolean)
    }

    private val key = "sharp:$packageName:$pluginId:$versionCode"

    var sharp: Boolean
        get() = store.get(key) ?: false
        set(value) = store.put(key, value)

    companion object {
        /** The choice for [packageName] as installed now, kept in MeloPresto Jammer's preferences; a version that cannot be read is kept as -1. */
        fun of(context: android.content.Context, packageName: String, pluginId: String): SynthScreenSharpChoice {
            val versionCode = runCatching {
                androidx.core.content.pm.PackageInfoCompat.getLongVersionCode(context.packageManager.getPackageInfo(packageName, 0))
            }.getOrDefault(-1L)
            val preferences = context.getSharedPreferences("synth_screen", android.content.Context.MODE_PRIVATE)
            return SynthScreenSharpChoice(object : Store {
                override fun get(key: String): Boolean? = if (preferences.contains(key)) preferences.getBoolean(key, false) else null
                override fun put(key: String, value: Boolean) {
                    preferences.edit().putBoolean(key, value).apply()
                }
            }, packageName, pluginId, versionCode)
        }
    }
}


