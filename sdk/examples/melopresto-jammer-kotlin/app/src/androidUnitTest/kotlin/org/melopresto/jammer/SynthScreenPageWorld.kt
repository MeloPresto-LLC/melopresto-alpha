// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.random.Random
import kotlin.test.assertTrue
import org.melopresto.jammer.aaphost.ScreenMessageGate
import org.melopresto.jammer.aaphost.ScreenMessages

/**
 * A stand-in for a plug-in app. [layout] gives the size it lays its screen out at when it is told a content size; it
 * replies with every size it lays out at (and, with [replyEveryMessage], to every message), twice with [twice], never
 * with [silent]; with [newSurfaceEveryMessage] it also answers every viewport message with a new screen (surface
 * package). [spontaneous] is the app changing its own size by itself (the jammist's choice in the app's own menu).
 */
internal class FakeApp(
    /** The size it prefers. Until it is first told a size it has laid nothing out, so its first message always lays out. */
    val preferred: PixelSize,
    val layout: (told: PixelSize, now: PixelSize) -> PixelSize = { told, _ -> told },
    val replyEveryMessage: Boolean = false,
    val twice: Boolean = false,
    val silent: Boolean = false,
    val newSurfaceEveryMessage: Boolean = false,
) {
    sealed interface Event {
        data class Reply(val size: PixelSize) : Event
        data object Surface : Event
    }

    var laidOutAt = PixelSize(0, 0)
        private set
    val pending = ArrayList<Event>()
    var received = 0
        private set

    /** The connection: it sends its screen, then lays it out at the size it is told. */
    fun connect(told: PixelSize) {
        pending += Event.Surface
        lay(told, always = true)
    }

    fun receive(told: PixelSize) {
        received++
        if (newSurfaceEveryMessage) pending += Event.Surface
        lay(told, always = replyEveryMessage)
    }

    private fun lay(told: PixelSize, always: Boolean) {
        val next = layout(told, laidOutAt)
        if (next != laidOutAt || always) {
            laidOutAt = next
            queue(next)
        }
    }

    fun spontaneous(size: PixelSize) {
        laidOutAt = size
        queue(size)
    }

    private fun queue(size: PixelSize) {
        if (silent) return
        pending += Event.Reply(size)
        if (twice) pending += Event.Reply(size)
    }
}

/**
 * The page as the app runs it, wired from page open: the real [SynthScreenExchange], the real gate and single sending
 * place of aap-host ([ScreenMessageGate], [ScreenMessages], as AapSynthScreen uses them, including its message after a
 * new surface package), the real split ([SynthScreenSplit.panelHeightPx]: the panel follows the own size, the notices
 * and the button-field's share), and a [FakeApp] both ways. Credits are granted only by the input methods, as the page
 * grants them.
 */
internal class PageWorld(val app: FakeApp, sharp: Boolean = true, val windowWidth: Int = 1080, val windowHeight: Int = 2424, seed: Int = 1) {
    var clock = 0L
    private val heading = 110
    private val noticeSlot = 160
    val gate = ScreenMessageGate()
    val prompted = ArrayList<Long>()
    val budgeted = ArrayList<Long>()
    /** Whether the screen now being connected was built with a connection token (cleared once its connection is made). */
    private var withToken = true
    /** Page openings and display moves: the acts that give a screen its token. */
    var tokenActs = 1
        private set
    /** Connections made with their screen's token. */
    val tokenConnects = ArrayList<Long>()
    /** When each refusal happened. */
    val refusedAt = ArrayList<Long>()
    /** Why the screen failed, if it did: AapSynthScreen's reasons. */
    var failed: String? = null
        private set
    val credits = ArrayList<Long>()
    private var connected = false
    private var surface = false
    private var latest: IntArray? = null
    var laidOut = false
        private set
    private var panel = 0
    private var needs: Int? = null
    private val timers = ArrayList<Pair<Long, Int>>()
    private val random = Random(seed)

    /** Every permit, with its time, cause and content size, for a failure's message. */
    val journal = ArrayList<String>()

    private val recorder = ScreenMessages.Recorder { permit, cause, shown ->
        journal += "$clock $permit $cause ${shown[2]}x${shown[3]}"
        when {
            // A connection with its token: given by the act that made the screen, not by a credit.
            permit == ScreenMessageGate.Permit.PROMPTED && cause == "connect" && withToken -> tokenConnects += clock
            permit == ScreenMessageGate.Permit.PROMPTED -> prompted += clock
            permit == ScreenMessageGate.Permit.BUDGETED -> budgeted += clock
            else -> refusedAt += clock
        }
    }

    /** One screen's sending place, as AapSynthScreen makes it: with the connection token when an act made the screen. */
    private var messages = ScreenMessages(gate, true, { shown -> app.receive(PixelSize(shown[2], shown[3])) }, recorder)

    /** AapSynthScreen.tell, as it is. */
    val exchange = SynthScreenExchange(sharp, object : SynthScreenExchange.Outbox {
        override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery {
            if (failed != null) return SynthScreenExchange.Delivery.Refused
            val shown = intArrayOf(tell.viewportWidth, tell.viewportHeight, tell.contentWidth, tell.contentHeight, tell.scrollX, tell.scrollY)
            latest = shown
            if (!connected) {
                val connectedOk = messages.connect("connect", shown, clock)
                withToken = false
                if (!connectedOk) {
                    failed = "stopped"
                    return SynthScreenExchange.Delivery.Refused
                }
                connected = true
                app.connect(tell.content)
                return SynthScreenExchange.Delivery.Kept
            }
            if (!surface) return SynthScreenExchange.Delivery.Kept
            return if (messages.send(shown, cause, clock)) SynthScreenExchange.Delivery.Sent else SynthScreenExchange.Delivery.Refused
        }

        override val stopped: Boolean get() = gate.isStopped
    })

    private fun carry(output: SynthScreenExchange.Output) {
        output.timer?.let { timers += (clock + it.millis) to it.id }
    }

    /**
     * The page's layout, frame by frame as the page does it: first the notice (composition), then the height the screen
     * needs (an effect after composition, so a frame later); each new panel height is a panel change of its own.
     */
    private fun layout() {
        val own = exchange.natural
        val notice = SynthScreenSplit.notice(asking = !surface, laidOut = laidOut, stopped = exchange.stopped)
        applyPanel(SynthScreenSplit.panelHeightPx(windowWidth, windowHeight, heading, noticeSlot, needs, notice))
        val now = if (surface && laidOut && own != null) heading + SynthScreenSplit.fittedHeightPx(windowWidth, own.width, own.height) else null
        needs = SynthScreenSplit.stableNeeds(needs, now)
        applyPanel(SynthScreenSplit.panelHeightPx(windowWidth, windowHeight, heading, noticeSlot, needs, notice))
    }

    /** Panel changes made by layout. */
    var panelChanges = 0
        private set

    private fun applyPanel(height: Int) {
        if (height == panel) return
        panel = height
        panelChanges++
        carry(exchange.panelChanged(windowWidth, height, clock))
    }

    /**
     * The screen asked for again: a move to another display ([token] true, a real act) or the page's own retry. A new
     * connection and a new sending place; the gate and the exchange stay the page's.
     */
    fun reconnect(token: Boolean) {
        // A display move gives the new screen a token and no credit, as the page's DisplayListener does.
        withToken = token
        if (token) tokenActs++
        connected = false
        surface = false
        laidOut = false
        messages = ScreenMessages(gate, token, { shown -> app.receive(PixelSize(shown[2], shown[3])) }, recorder)
        carry(exchange.opened(app.preferred.width, app.preferred.height, clock))
        layout()
    }

    private fun input() {
        gate.grantCredit(clock)
        credits += clock
    }

    /** A touch on the move layer: input for its message and for the view standing still after it, as the page grants. */
    private fun touchInput() {
        input()
        input()
    }

    /** The page opened; the plug-in's preferred size comes [preferredAfterMillis] later (the bind and its round trip). */
    fun open(preferredAfterMillis: Long = 0) {
        layout()
        clock += preferredAfterMillis
        carry(exchange.opened(app.preferred.width, app.preferred.height, clock))
        layout()
    }

    /** The jammist picks a zoom in the app's own menu: a touch on the app's window, no credit for the page. */
    fun ownMenuPick(size: PixelSize) {
        clock += 1_500
        app.spontaneous(size)
        while (deliverOne()) Unit
    }

    /** The permit the connection took. */
    val connectPermit: String? get() = journal.firstOrNull { " connect " in it }?.split(" ")?.getOrNull(1)

    /** A pinch to [factor] times the fitted size: a few pointer events, then the view standing still. */
    fun zoomTo(factor: Float) {
        clock += 300
        repeat(3) { step ->
            touchInput()
            val view = exchange.view ?: return
            carry(exchange.moved(view.fitted().transformed(1f + (factor - 1f) * (step + 1) / 3, 0f, 0f, 0f, 0f), clock))
            layout()
            clock += 16
        }
        clock += 150
        carry(exchange.settled(clock))
        layout()
    }

    fun drag() {
        clock += 300
        touchInput()
        val view = exchange.view ?: return
        carry(exchange.moved(view.transformed(1f, 0f, 0f, -1f, -1f), clock))
        layout()
        clock += 150
        carry(exchange.settled(clock))
        layout()
    }

    fun sharp(on: Boolean) {
        clock += 300
        input()
        carry(exchange.sharpTurned(on, clock))
        layout()
    }

    /** Delivers one event from the app: the first, or with [anyOrder] any one. Returns false when none waits. */
    fun deliverOne(anyOrder: Boolean = false): Boolean {
        if (app.pending.isEmpty()) return false
        val event = app.pending.removeAt(if (anyOrder) random.nextInt(app.pending.size) else 0)
        clock += 16
        when (event) {
            is FakeApp.Event.Surface -> {
                if (failed != null) return true
                // AapSynthScreen.reply(): a new screen is admitted (at most 8 in 10 s, or the screen fails), placed,
                // and told the part to show, through the gate.
                if (!messages.admitSurface(clock)) {
                    failed = "too many new screens"
                    return true
                }
                surface = true
                messages.surfaceArrived(latest, clock)
            }
            is FakeApp.Event.Reply -> {
                if (failed != null) return true
                laidOut = true
                carry(exchange.replied(event.size.width, event.size.height, clock))
            }
        }
        layout()
        return true
    }

    fun passTime(millis: Long) {
        clock += millis
        val due = timers.filter { it.first <= clock }
        timers.removeAll(due)
        due.forEach { carry(exchange.timerRanOut(it.second, clock)) }
        layout()
    }

    /** Lets every event arrive and every timer fire, at most [limit] steps. */
    fun settle(limit: Int = 20_000, anyOrder: Boolean = false) {
        var steps = 0
        while (steps++ < limit) {
            if (!deliverOne(anyOrder)) {
                passTime(SynthScreenExchange.WaitMillis)
                if (app.pending.isEmpty()) return
            }
        }
    }

    /**
     * The bound, counted at the gate: every prompted message used a credit granted by input within its lifetime; at
     * most [ScreenMessageGate.BUDGET_MESSAGES] budgeted in any [ScreenMessageGate.BUDGET_WINDOW_MILLIS]; none after the
     * first refusal.
     */
    fun assertBounded(label: String) {
        for (t in prompted) assertTrue(credits.any { it <= t && t - it < ScreenMessageGate.CREDIT_LIFETIME_MILLIS }, "$label: a prompted message at $t with no input within ${ScreenMessageGate.CREDIT_LIFETIME_MILLIS} ms")
        assertTrue(prompted.size <= credits.size, "$label: ${prompted.size} prompted messages for ${credits.size} credits")
        for (t in budgeted) {
            val inWindow = budgeted.count { it >= t && it < t + ScreenMessageGate.BUDGET_WINDOW_MILLIS }
            assertTrue(inWindow <= ScreenMessageGate.BUDGET_MESSAGES, "$label: $inWindow budgeted messages within ${ScreenMessageGate.BUDGET_WINDOW_MILLIS} ms")
        }
        assertTrue(tokenConnects.size <= tokenActs, "$label: ${tokenConnects.size} token connections for $tokenActs openings and display moves")
        refusedAt.firstOrNull()?.let { first ->
            assertTrue(budgeted.none { it > first }, "$label: a budgeted message after the first refusal at $first")
        }
    }

    /** Every message that left the page. */
    val sent: Int get() = prompted.size + budgeted.size + tokenConnects.size
}

/** AapSynthScreen's failure reasons, as the test world records them. */
internal object AapSynthScreenReasons {
    const val TooManyScreens = "too many new screens"
}
