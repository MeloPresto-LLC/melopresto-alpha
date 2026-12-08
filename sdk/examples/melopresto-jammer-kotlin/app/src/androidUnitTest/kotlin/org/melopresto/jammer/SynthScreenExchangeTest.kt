// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import java.io.File
import kotlin.math.abs
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.melopresto.jammer.aaphost.ScreenMessageGate
import org.melopresto.jammer.aaphost.ScreenMessages

class SynthScreenExchangeTest {
    private val own = PixelSize(2225, 1387)

    // The gate, on its own.

    @Test
    fun withNoInputALoopingCallerGetsAtMostTheBudgetAndThenNothing() {
        val gate = ScreenMessageGate()
        var sent = 0
        var firstRefusal = -1L
        for (now in 0L until 60_000L) {
            val permit = gate.permit(now)
            if (permit != ScreenMessageGate.Permit.REFUSED) sent++ else if (firstRefusal < 0) firstRefusal = now
            assertFalse(firstRefusal >= 0 && permit != ScreenMessageGate.Permit.REFUSED, "a permit after the first refusal at $now")
        }
        assertEquals(ScreenMessageGate.BUDGET_MESSAGES, sent)
        assertTrue(gate.isStopped)
    }

    @Test
    fun creditsComeFromInputExpireAndCannotBeSaved() {
        val gate = ScreenMessageGate()
        repeat(5) { gate.grantCredit(0) }
        assertEquals(ScreenMessageGate.Permit.PROMPTED, gate.permit(10))
        assertEquals(ScreenMessageGate.Permit.PROMPTED, gate.permit(10))
        assertEquals(ScreenMessageGate.Permit.BUDGETED, gate.permit(10), "at most ${ScreenMessageGate.MAX_CREDITS} held")
        gate.grantCredit(100)
        assertEquals(ScreenMessageGate.Permit.BUDGETED, gate.permit(100 + ScreenMessageGate.CREDIT_LIFETIME_MILLIS), "a credit lasts ${ScreenMessageGate.CREDIT_LIFETIME_MILLIS} ms")
        // Stopped: budgeted permits never again, prompted ones still.
        repeat(20) { gate.permit(2_000) }
        assertTrue(gate.isStopped)
        assertEquals(ScreenMessageGate.Permit.REFUSED, gate.permit(60_000))
        gate.grantCredit(60_000)
        assertEquals(ScreenMessageGate.Permit.PROMPTED, gate.permit(60_100))
    }

    @Test
    fun theSendingPlaceSendsNothingTheGateRefuses() {
        val gate = ScreenMessageGate()
        var handed = 0
        val messages = ScreenMessages(gate, false, { handed++ }) { _, _, _ -> }
        val shown = intArrayOf(100, 100, 200, 200, 0, 0)
        repeat(50) { messages.surfaceArrived(shown, it.toLong()) }
        assertEquals(ScreenMessageGate.BUDGET_MESSAGES, handed)
        assertFalse(messages.connect("connect", shown, 100), "a new connection with no token and no credit, stopped: refused")
        // A screen made by an act (the page opened, a move to another display) connects with its token, also when stopped; once.
        val again = ScreenMessages(gate, true, { handed++ }) { _, _, _ -> }
        assertTrue(again.connect("connect", shown, 200))
        assertFalse(again.connect("connect", shown, 300))
    }

    // The whole page, from open, against apps that misbehave.

    @Test
    fun finding1AppAlternatingTwoShapesOnEveryMessageIsBounded() {
        val a = PixelSize(1200, 800)
        val b = PixelSize(1200, 700)
        for (sharp in listOf(false, true)) {
            val world = PageWorld(FakeApp(a, layout = { _, now -> if (now == a) b else a }, replyEveryMessage = true), sharp = sharp)
            world.open()
            world.settle()
            world.passTime(60_000)
            world.settle()
            world.assertBounded("alternating shapes, sharp $sharp")
            assertTrue(world.sent <= world.credits.size + ScreenMessageGate.BUDGET_MESSAGES + 1, "sharp $sharp: ${world.sent} sent: ${world.journal}")
            assertTrue(world.app.pending.isEmpty(), "sharp $sharp: the exchange came to rest")
        }
    }

    @Test
    fun onceStoppedAReplyChangesOnlyTheSizeTheViewIsScaledFrom() {
        var refuse = false
        val sent = ArrayList<PixelSize>()
        val m = SynthScreenExchange(true, object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery = if (refuse) SynthScreenExchange.Delivery.Refused else { sent += tell.content; SynthScreenExchange.Delivery.Sent }
            override val stopped: Boolean get() = refuse
        })
        m.panelChanged(2076, 855, 0)
        m.opened(own.width, own.height, 0)
        m.replied(own.width, own.height, 10)
        val before = sent.size
        refuse = true
        val other = PixelSize(1200, 700)
        assertNull(m.replied(other.width, other.height, 20).timer)
        assertTrue(m.stopped)
        assertEquals(own, m.natural, "the own size, which the page's layout follows, is not changed by a reply")
        assertEquals(other, m.drawn, "the view is scaled from what the app draws")
        assertEquals(before, sent.size, "nothing more was sent")
    }

    @Test
    fun finding2AppAnsweringEveryMessageWithANewScreenIsBoundedAndClosed() {
        val world = PageWorld(FakeApp(own, newSurfaceEveryMessage = true))
        world.open()
        repeat(40) { world.drag() ; while (world.deliverOne()) Unit }
        world.assertBounded("new screen per message")
        assertEquals(AapSynthScreenReasons.TooManyScreens, world.failed, "more than ${ScreenMessages.MAX_SURFACES} new screens in ${ScreenMessages.SURFACE_WINDOW_MILLIS} ms close the screen")
        assertTrue(world.app.received <= world.credits.size + ScreenMessageGate.BUDGET_MESSAGES, "${world.app.received} messages reached the app")
    }

    @Test
    fun anOrdinaryAppIsNeverClosedForItsScreens() {
        val world = PageWorld(FakeApp(own), windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        repeat(30) { world.drag(); world.settle() }
        assertNull(world.failed)
    }

    @Test
    fun theAlternatingAdversaryStillStopsAtTheBound() {
        val a = PixelSize(1200, 800)
        val world = PageWorld(FakeApp(a, layout = { _, n -> if (n == a) PixelSize(1200, 700) else a }, replyEveryMessage = true))
        world.open()
        repeat(30) { world.drag() }
        world.settle()
        world.assertBounded("alternating, with touches")
        assertTrue(world.budgeted.size <= ScreenMessageGate.BUDGET_MESSAGES * (1 + world.clock / ScreenMessageGate.BUDGET_WINDOW_MILLIS))
    }

    @Test
    fun aPanelChangeWithNoCreditBehindItIsBudgeted() {
        val world = PageWorld(FakeApp(own))
        world.open(); world.settle()
        val before = world.budgeted.size
        world.app.spontaneous(PixelSize(1200, 700)) // a new shape: the panel follows the fitted height
        world.settle()
        assertTrue(world.panelChanges > 0)
        assertTrue(world.journal.any { " BUDGETED panel" in it }, world.journal.joinToString("; "))
        assertTrue(world.budgeted.size > before)
    }

    @Test
    fun aRetryAndADisplayMoveEachMakeANewConnection() {
        val world = PageWorld(FakeApp(own), windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        world.reconnect(token = true) // a move to another display
        world.settle()
        assertEquals(2, world.journal.count { "PROMPTED connect" in it }, world.journal.joinToString("; "))
        world.reconnect(token = false) // the page's own retry: no token
        world.settle()
        assertTrue(world.journal.last { " connect " in it }.contains("BUDGETED"), world.journal.joinToString("; "))
    }

    @Test
    fun review6Item1TheConnectionUsesTheOpeningsTokenEvenWhenThePreferredSizeComesLate() {
        val world = PageWorld(FakeApp(own), sharp = false, windowWidth = 2076, windowHeight = 2152)
        world.open(preferredAfterMillis = 1_200)
        assertEquals("PROMPTED", world.connectPermit, world.journal.joinToString("; "))
    }

    @Test
    fun review6Item2OrdinaryUseWithOwnMenuPicksDoesNotStopThePage() {
        val app = FakeApp(own)
        // A folded phone held upright, where the panel follows the screen's fitted height.
        val world = PageWorld(app, sharp = false)
        world.open(preferredAfterMillis = 1_200)
        while (world.deliverOne()) Unit
        val zooms = listOf(PixelSize(2781, 1734), PixelSize(3337, 2080), PixelSize(3893, 2425), PixelSize(4450, 2774), PixelSize(3337, 2080), own)
        for (size in zooms) world.ownMenuPick(size)
        assertFalse(world.gate.isStopped, world.journal.joinToString("; "))
        assertEquals(own, world.exchange.natural)
        assertEquals(own, app.laidOutAt)
    }

    @Test
    fun threePixelsOverFromOpenIsBoundedAndSaysSo() {
        for (offset in listOf(3, -3)) {
            val world = PageWorld(FakeApp(own, layout = { t, _ -> PixelSize(t.width + offset, t.height + offset) }), sharp = false)
            world.open()
            world.settle()
            world.assertBounded("offset $offset")
            assertFalse(world.exchange.failure != null, "offset $offset failed")
            assertEquals(SynthScreenSplit.Notice.Stopped, SynthScreenSplit.notice(asking = false, laidOut = true, stopped = world.exchange.stopped), "offset $offset: the page says it stopped: ${world.journal}")
            // The jammist's next touch restates the size with its credit, and the view agrees with the app.
            world.drag(); world.settle()
            assertEquals(world.app.laidOutAt, world.exchange.drawn)
        }
    }

    @Test
    fun sequence3AnAppThatRoundsIsNotAskedAgainAndKeepsItsOwnSize() {
        val app = FakeApp(own, layout = { t, _ -> PixelSize((t.width + 15) / 16 * 16, (t.height + 15) / 16 * 16) })
        val world = PageWorld(app, windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        val ownAtOpen = world.exchange.natural
        val before = world.app.received
        world.zoomTo(1.6f); world.settle()
        assertTrue(world.app.received - before <= 5, "${world.app.received - before} messages for one pinch")
        world.drag(); world.settle()
        assertEquals(ownAtOpen, world.exchange.natural)
        assertEquals(app.laidOutAt, world.exchange.drawn)
        world.sharp(false); world.settle()
        assertEquals(ownAtOpen, world.exchange.natural)
        assertEquals(app.laidOutAt, world.exchange.drawn)
        world.assertBounded("rounding")
    }

    @Test
    fun sequence4TheJammistsChoiceInTheAppsOwnMenuIsKeptWithTheZoom() {
        val app = FakeApp(own)
        val world = PageWorld(app, sharp = false, windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        world.zoomTo(2f); world.settle()
        val zoom = world.exchange.view!!.zoom
        val bigger = PixelSize(3337, 2080)
        app.spontaneous(bigger); world.settle()
        assertEquals(bigger, world.exchange.natural)
        assertEquals(zoom, world.exchange.view!!.zoom, "the jammist's zoom is kept across the app's own choice")
        app.spontaneous(own); world.settle()
        world.drag(); world.settle()
        assertEquals(own, app.laidOutAt, "the app is not sent back to the size the jammist left")
        assertEquals(own, world.exchange.natural)
        assertEquals(own, world.exchange.drawn)
        world.assertBounded("own menu")
    }

    /**
     * Surge XT's own zoom, as measured: the editor takes the size of its zoom (the app's own choice), the view the page
     * last sized reasserts the size it was told a few milliseconds later, and on each message the editor takes its
     * zoom's size again unless it is told that size.
     */
    @Test
    fun theAppsOwnZoomFromItsMenuSettlesWithOneMessage() {
        val own = PixelSize(2225, 1387)
        var zoomSize = own
        var params = own
        lateinit var app: FakeApp
        app = FakeApp(own, layout = { told, _ ->
            params = told
            zoomSize.takeIf { told != it }?.let { z -> app.pending += FakeApp.Event.Reply(z) }
            told
        })
        val world = PageWorld(app, sharp = true, windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        zoomSize = PixelSize(3893, 2425)
        app.spontaneous(zoomSize)
        app.pending += FakeApp.Event.Reply(params) // the view reasserting the size it was told, 5 ms later
        val budgetedBefore = world.budgeted.size
        world.settle()
        assertEquals(zoomSize, world.exchange.natural)
        assertFalse(world.exchange.stopped, world.journal.joinToString("; "))
        assertTrue(world.budgeted.size - budgetedBefore <= 2, "${world.budgeted.size - budgetedBefore} budgeted messages")
        assertEquals(zoomSize, params, "the app is left at its own zoom's size")
        world.assertBounded("own zoom")
    }

    @Test
    fun withSharpSavedOnThePageAsksAfterTheFirstLayoutAndAfterAnOwnChoice() {
        val app = FakeApp(PixelSize(1000, 600))
        val world = PageWorld(app, sharp = true, windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        assertEquals(PixelSize(2076, 1246), app.laidOutAt, "the page asked for the size shown after the first layout")
        app.spontaneous(PixelSize(900, 600)); world.settle()
        assertEquals(PixelSize(2076, 1384), app.laidOutAt, "and after the app's own choice")
        world.assertBounded("sharp saved on")
    }

    @Test
    fun aLateAnswerToAnAskThatTimedOutIsNotTakenForTheOwnSize() {
        val app = FakeApp(own)
        val world = PageWorld(app, windowWidth = 2076, windowHeight = 2152)
        world.open(); world.settle()
        world.zoomTo(2f)
        val held = ArrayList(app.pending)
        app.pending.clear()
        world.passTime(SynthScreenExchange.WaitMillis)
        assertTrue(world.exchange.gaveUp)
        app.pending.addAll(0, held)
        world.settle()
        assertEquals(own, world.exchange.natural)
        assertEquals(app.laidOutAt, world.exchange.drawn)
        world.assertBounded("late answer")
    }

    @Test
    fun manyBehavioursAndRandomMixesStayBoundedAndAgreeWhenSettled() {
        val a = PixelSize(1200, 800)
        val behaviours: List<Pair<String, () -> FakeApp>> = listOf(
            "exact" to { FakeApp(own) },
            "over" to { FakeApp(own, layout = { t, _ -> PixelSize(t.width + 5, t.height + 5) }) },
            "under" to { FakeApp(own, layout = { t, _ -> PixelSize(t.width - 5, t.height - 5) }) },
            "rounds" to { FakeApp(own, layout = { t, _ -> PixelSize(t.width / 10 * 10, t.height / 10 * 10) }) },
            "fixed" to { FakeApp(own, layout = { _, _ -> own }) },
            "alternating shapes" to { FakeApp(a, layout = { _, n -> if (n == a) PixelSize(1200, 700) else a }, replyEveryMessage = true) },
            "every message" to { FakeApp(own, replyEveryMessage = true) },
            "twice" to { FakeApp(own, twice = true) },
            "new screen per message" to { FakeApp(own, newSurfaceEveryMessage = true) },
            "earlier size" to { FakeApp(own, layout = { t, n -> if (t.width % 2 == 0) n else t }) },
            "silent" to { FakeApp(own, silent = true) },
        )
        for ((name, make) in behaviours) {
            for (seed in 1..6) {
                val app = make()
                val world = PageWorld(app, sharp = seed % 3 != 0, seed = seed)
                val random = Random(seed)
                world.open()
                repeat(600) {
                    when (random.nextInt(12)) {
                        0 -> world.zoomTo(1f + random.nextFloat() * 3f)
                        1 -> world.drag()
                        2 -> world.sharp(random.nextBoolean())
                        3 -> app.spontaneous(PixelSize(1500 + random.nextInt(3000), 1000 + random.nextInt(2000)))
                        4, 5 -> world.passTime(random.nextLong(50, 2_500))
                        else -> world.deliverOne(anyOrder = seed % 2 == 0)
                    }
                }
                world.settle()
                world.passTime(30_000)
                world.settle()
                world.assertBounded("$name, seed $seed")
                // A closed screen (too many new screens) is not compared: it shows nothing.
                if (name != "silent" && seed % 2 == 1 && world.failed == null) {
                    world.drag(); world.settle()
                    assertEquals(app.laidOutAt, world.exchange.drawn, "$name, seed $seed: settled, the view is scaled from the size the app draws")
                }
            }
        }
    }

    // The machine's own rules.

    private fun machine(sharp: Boolean = true, refuse: Boolean = false): Pair<SynthScreenExchange, ArrayList<PixelSize>> {
        val sent = ArrayList<PixelSize>()
        var stopped = false
        val m = SynthScreenExchange(sharp, object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery {
                if (refuse) { stopped = true; return SynthScreenExchange.Delivery.Refused }
                sent += tell.content
                return SynthScreenExchange.Delivery.Sent
            }
            override val stopped: Boolean get() = stopped
        })
        m.panelChanged(2076, 855, 0)
        m.opened(own.width, own.height, 0)
        return m to sent
    }

    @Test
    fun withSharpOnTheFirstLayoutItselfAsksWhenTheSizeShownIsLarger() {
        // No layout change follows the first reply here: the ask must come from the first layout alone.
        val sent = ArrayList<PixelSize>()
        val m = SynthScreenExchange(true, object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery { sent += tell.content; return SynthScreenExchange.Delivery.Sent }
            override val stopped = false
        })
        m.panelChanged(2076, 855, 0)
        m.opened(1000, 600, 0)
        assertNotNull(m.replied(1000, 600, 10).timer)
        assertEquals(PixelSize(2076, 1246), sent.last())
    }

    @Test
    fun aSizeThatCannotBeShownFailsTheScreenWithANotice() {
        for (size in listOf(PixelSize(0, 900), PixelSize(-3, 900), PixelSize(8193, 900))) {
            val (m, _) = machine()
            assertNotNull(m.replied(size.width, size.height, 100).failure, "$size")
        }
        val (none, sent) = machine()
        none.opened(0, 0, 0)
        assertEquals(SynthScreenExchange.FallbackSize, sent.last(), "0 by 0 states no size: the fallback")
    }

    @Test
    fun aRefusedMessageLeavesWhatThePlugInWasToldAndStopsThePage() {
        val (m, _) = machine(refuse = true)
        assertNull(m.told, "the connection was refused: nothing told")
        assertTrue(m.stopped)
        assertFalse(m.sharp)
    }

    @Test
    fun onlyTheSendingPlaceHandsAViewportMessageToTheOtherApp() {
        val aapHost = File("../aap-host/src/main")
        val sources = aapHost.walkTopDown().filter { it.isFile && (it.name.endsWith(".java") || it.name.endsWith(".kt")) }.toList()
        assertTrue(sources.size >= 4, "${sources.map { it.name }}")
        for (file in sources) {
            val text = file.readText()
            if (file.name == "AapSynthScreen.java") continue
            // ScreenReply reads replies; no other file builds a message (puts a key in a bundle) or holds a Messenger.
            assertFalse(Regex("""put\w*\(AudioPluginViewService\.""").containsMatchIn(text) || "Messenger" in text || "OPCODE_CONFIGURE_VIEWPORT" in text,
                "${file.name} builds or sends a screen message outside AapSynthScreen")
        }
        val screen = File(aapHost, "java/org/melopresto/jammer/aaphost/AapSynthScreen.java").readText()
        // The viewport message is built in one method and handed over only by the sender given to ScreenMessages.
        assertEquals(2, Regex("""viewportMessage\(""").findAll(screen).count(), "viewportMessage: its definition and the one sender")
        assertTrue(Regex("""new ScreenMessages\(gate, connectionToken, shown -> send\(viewportMessage\(shown\), false\)""").containsMatchIn(screen))
        assertEquals(1, Regex("""OPCODE_CONFIGURE_VIEWPORT""").findAll(screen).count(), "the viewport opcode appears once, in viewportMessage")
        // The connection, which carries a content size, is built only after its permit.
        assertEquals(1, Regex("""OPCODE_CONNECT\b""").findAll(screen).count())
        val connect = screen.substring(screen.indexOf("private void connectWhenAttached()"), screen.indexOf("data.putInt(AudioPluginViewService.MESSAGE_KEY_HEIGHT"))
        val permitAt = connect.indexOf("messages.connect(")
        assertTrue(permitAt >= 0 && permitAt < connect.indexOf("OPCODE_CONNECT") && permitAt < connect.indexOf("MESSAGE_KEY_WIDTH"), "the connection takes its permit before it is built")
        // A new screen is admitted before it is placed.
        val reply = screen.substring(screen.indexOf("private void reply(Message message)"))
        assertTrue(reply.indexOf("messages.admitSurface(") in 0 until reply.indexOf("setChildSurfacePackage(arrived)"))
        val sending = File(aapHost, "java/org/melopresto/jammer/aaphost/ScreenMessages.java").readText()
        assertEquals(1, Regex("""sender\.send\(""").findAll(sending).count())
        val sendMethod = sending.substring(sending.indexOf("public boolean send("), sending.indexOf("sender.send("))
        assertTrue("gate.permit(" in sendMethod, "the one send takes a permit first")
        // No file of the app module reaches the plug-in's screen service, or builds a screen message, another way.
        val app = File("src/androidMain").walkTopDown().filter { it.isFile && (it.name.endsWith(".kt") || it.name.endsWith(".java")) }
        for (file in app) {
            val text = file.readText()
            // (Messenger is used elsewhere in the app for other services; the screen service is AAP's AudioPluginViewService.)
            assertFalse("AudioPluginViewService" in text || "OPCODE_CONFIGURE_VIEWPORT" in text || "MESSAGE_KEY_CONTENT_WIDTH" in text, "${file.name} reaches the plug-in's screen service directly")
        }
    }

    @Test
    fun aStoppedPageAsksForNothing() {
        val sent = ArrayList<PixelSize>()
        var stopped = false
        val m = SynthScreenExchange(true, object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String): SynthScreenExchange.Delivery { sent += tell.content; return SynthScreenExchange.Delivery.Sent }
            override val stopped: Boolean get() = stopped
        })
        m.panelChanged(2076, 855, 0)
        m.opened(own.width, own.height, 0)
        m.replied(own.width, own.height, 10)
        stopped = true
        m.moved(m.view!!.transformed(2.5f, 0f, 0f, 0f, 0f), 20)
        assertNull(m.settled(200).timer, "no ask")
        assertNull(m.asked)
        assertEquals(own, sent.last(), "only the own size is stated")
    }

    @Test
    fun aKeptMessageSetsNoInFlightSize() {
        var delivery = SynthScreenExchange.Delivery.Kept
        val m = SynthScreenExchange(false, object : SynthScreenExchange.Outbox {
            override fun send(tell: SynthScreenExchange.Tell, cause: String) = delivery
            override val stopped = false
        })
        m.panelChanged(2076, 855, 0)
        m.opened(own.width, own.height, 0)
        m.replied(own.width, own.height, 10)
        delivery = SynthScreenExchange.Delivery.Sent
        val bigger = PixelSize(3337, 2080)
        m.replied(bigger.width, bigger.height, 20) // its own choice, restated: sent
        delivery = SynthScreenExchange.Delivery.Kept
        m.replied(own.width, own.height, 30) // within 250 ms, the size told before: made before the restatement reached it
        assertEquals(bigger, m.natural)
        val other = PixelSize(3893, 2425)
        m.replied(other.width, other.height, 2_000) // its own choice again, restated, but only kept
        m.replied(bigger.width, bigger.height, 2_010) // the size told before a kept message: a real choice
        assertEquals(bigger, m.natural, "a kept message cannot have a reply made before it")
    }

    @Test
    fun theWindowSignalAndTheStableHeight() {
        assertTrue(SynthScreenSplit.windowResized(1080, 2424, 1080, 1800))
        assertFalse(SynthScreenSplit.windowResized(1080, 2424, 1080, 2424))
        assertFalse(SynthScreenSplit.windowResized(0, 0, 1080, 2424), "the first layout of the window is not a change")
        assertEquals(1295, SynthScreenSplit.stableNeeds(1295, 1294))
        assertEquals(1300, SynthScreenSplit.stableNeeds(1295, 1300))
        assertNull(SynthScreenSplit.stableNeeds(1295, null))
    }

    @Test
    fun theSizeAskedForIsTheSizeShownWithinTheBounds() {
        assertEquals(PixelSize(3322, 2071), SynthScreenLimit.drawnSize(3322, 2071))
        assertEquals(PixelSize(3668, 2286), SynthScreenLimit.drawnSize(5398, 3365))
        val bounded = SynthScreenLimit.drawnSize(8304, 5176)!!
        assertTrue(bounded.width.toLong() * bounded.height <= SynthScreenLimit.MaxDrawnPixels)
        assertTrue(abs(bounded.width.toDouble() / bounded.height - 8304.0 / 5176) < 0.002)
        assertTrue(SynthScreenLimit.admits(4450, 2774))
        assertFalse(SynthScreenLimit.admits(SynthScreenLimit.MaxSidePx + 1, 100))
    }

    @Test
    fun noticesTakeOneHeightSoAChangeOfWordingMovesNothing() {
        val asking = SynthScreenSplit.panelHeightPx(1080, 2424, 110, 160, null, SynthScreenSplit.Notice.Asking)
        val waiting = SynthScreenSplit.panelHeightPx(1080, 2424, 110, 160, null, SynthScreenSplit.Notice.Waiting)
        val stopped = SynthScreenSplit.panelHeightPx(1080, 2424, 110, 160, null, SynthScreenSplit.Notice.Stopped)
        assertEquals(asking, waiting)
        assertEquals(waiting, stopped)
        assertEquals(asking + 160, SynthScreenSplit.panelHeightPx(1080, 2424, 110, 160, null, null))
    }

    @Test
    fun theSurfaceIsNeverLargerThanItsPanel() {
        assertEquals(Pair(2076, 600), SynthScreenFrame.childSize(2076, 855, 2076, 600, 1f))
        assertEquals(Pair(1038, 300), SynthScreenFrame.childSize(2076, 855, 2076, 600, 2f))
    }

    private class MapStore : SynthScreenSharpChoice.Store {
        val values = mutableMapOf<String, Boolean>()
        override fun get(key: String): Boolean? = values[key]
        override fun put(key: String, value: Boolean) { values[key] = value }
    }

    @Test
    fun theChoiceIsKeptForThatPlugInInThatBuildAndStartsOff() {
        val store = MapStore()
        assertFalse(SynthScreenSharpChoice(store, "org.example.synth", "plugin-a", versionCode = 60).sharp)
        SynthScreenSharpChoice(store, "org.example.synth", "plugin-a", versionCode = 60).sharp = true
        assertTrue(SynthScreenSharpChoice(store, "org.example.synth", "plugin-a", versionCode = 60).sharp)
        assertFalse(SynthScreenSharpChoice(store, "org.example.synth", "plugin-a", versionCode = 61).sharp)
        assertFalse(SynthScreenSharpChoice(store, "org.example.synth", "plugin-b", versionCode = 60).sharp)
    }
}
