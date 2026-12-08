// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.aaphost;

import java.util.ArrayDeque;

/**
 * The one count of messages MeloPresto Jammer sends a plug-in app about its
 * screen, kept for a page. Every such message must get a permit here, at the
 * place where it is handed to the other app, whatever caused it:
 *
 * <ul>
 * <li>{@link Permit#PROMPTED}: it uses an input credit. Credits are granted
 * only by real input ({@link #grantCredit}): the jammist's touch on the
 * page's move layer, a tap on "Sharp" or "Fit to width", the window's own size
 * changing.
 * At most {@link #MAX_CREDITS} are held, and each lasts
 * {@link #CREDIT_LIFETIME_MILLIS}, so they cannot be saved up.</li>
 * <li>{@link Permit#BUDGETED}: no credit is held; it draws from one budget of
 * {@link #BUDGET_MESSAGES} in any {@link #BUDGET_WINDOW_MILLIS}.</li>
 * <li>{@link Permit#REFUSED}: no credit, and the budget is spent or the page
 * has stopped. The message is not sent. The first refusal stops the page: no
 * budgeted permit is given again; prompted ones still are.</li>
 * </ul>
 *
 * A connection is made once per screen; the act that makes it (the page
 * being opened, a move to another display) gives that screen one connection
 * token, which does not expire and which only its connection can use
 * ({@link #permitConnect}). What bounds the page is that the budget is finite
 * in any window of time, not its number.
 *
 * Pure: the clock is passed in (Android's monotonic uptime), so it is tested
 * on the JVM. Used on the main thread alone.
 */
public final class ScreenMessageGate {
    public enum Permit { PROMPTED, BUDGETED, REFUSED }

    public static final int MAX_CREDITS = 2;
    public static final long CREDIT_LIFETIME_MILLIS = 1_000;
    public static final int BUDGET_MESSAGES = 16;
    public static final long BUDGET_WINDOW_MILLIS = 10_000;

    private final ArrayDeque<Long> credits = new ArrayDeque<>();
    private final ArrayDeque<Long> budget = new ArrayDeque<>();
    private boolean stopped;

    /** Real input at {@code nowMillis}: one credit, the oldest dropped if {@link #MAX_CREDITS} are held. */
    public void grantCredit(long nowMillis) {
        expire(nowMillis);
        if (credits.size() >= MAX_CREDITS) {
            credits.removeFirst();
        }
        credits.addLast(nowMillis);
    }

    /** The permit for one message at {@code nowMillis}. */
    public Permit permit(long nowMillis) {
        expire(nowMillis);
        if (!credits.isEmpty()) {
            credits.removeFirst();
            return Permit.PROMPTED;
        }
        if (stopped) {
            return Permit.REFUSED;
        }
        while (!budget.isEmpty() && nowMillis - budget.peekFirst() >= BUDGET_WINDOW_MILLIS) {
            budget.removeFirst();
        }
        if (budget.size() < BUDGET_MESSAGES) {
            budget.addLast(nowMillis);
            return Permit.BUDGETED;
        }
        stopped = true;
        return Permit.REFUSED;
    }

    /**
     * The permit for a connection at {@code nowMillis}: prompted with the
     * screen's connection token (also once the page has stopped); without
     * one, as any message.
     */
    public Permit permitConnect(long nowMillis, boolean token) {
        return token ? Permit.PROMPTED : permit(nowMillis);
    }

    /** Whether the page has stopped: a message was refused, and no budgeted permit is given again. */
    public boolean isStopped() {
        return stopped;
    }

    private void expire(long nowMillis) {
        while (!credits.isEmpty() && nowMillis - credits.peekFirst() >= CREDIT_LIFETIME_MILLIS) {
            credits.removeFirst();
        }
    }
}
