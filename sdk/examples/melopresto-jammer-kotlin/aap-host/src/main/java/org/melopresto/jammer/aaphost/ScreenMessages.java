// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.aaphost;

/**
 * The single place where a message about the screen's size and the part
 * shown is handed to the plug-in app: every such message, from whatever
 * caller, takes a permit from the page's {@link ScreenMessageGate} first, and
 * is not sent when refused. Pure: the sending itself is the {@link Sender}
 * passed in, so the rule is tested on the JVM.
 */
public final class ScreenMessages {
    /** Hands one viewport message to the other app: {viewport width, height, content width, height, scroll x, y}. */
    public interface Sender {
        void send(int[] viewport);
    }

    /** Told each permit, with its cause, for the log. */
    public interface Recorder {
        void permit(ScreenMessageGate.Permit permit, String cause, int[] viewport);
    }

    /** At most this many new screens (surface packages) from the app in any {@link #SURFACE_WINDOW_MILLIS}; each makes Android send the app a transaction. */
    public static final int MAX_SURFACES = 8;
    public static final long SURFACE_WINDOW_MILLIS = 10_000;

    private final ScreenMessageGate gate;
    private final java.util.ArrayDeque<Long> surfaces = new java.util.ArrayDeque<>();
    private boolean connectionToken;
    private final Sender sender;
    private final Recorder recorder;

    /** {@code connectionToken}: whether this screen was made by an act that gives it one (the page opened, a move to another display). */
    public ScreenMessages(ScreenMessageGate gate, boolean connectionToken, Sender sender, Recorder recorder) {
        this.gate = gate;
        this.connectionToken = connectionToken;
        this.sender = sender;
        this.recorder = recorder;
    }

    /** Sends {@code viewport} if the gate permits it; returns whether it was sent. */
    public boolean send(int[] viewport, String cause, long nowMillis) {
        ScreenMessageGate.Permit permit = gate.permit(nowMillis);
        recorder.permit(permit, cause, viewport);
        if (permit == ScreenMessageGate.Permit.REFUSED) {
            return false;
        }
        sender.send(viewport);
        return true;
    }

    /** A connection is opened: it needs a permit like a message, and opens only with one. */
    public boolean connect(String cause, int[] viewport, long nowMillis) {
        ScreenMessageGate.Permit permit = gate.permitConnect(nowMillis, connectionToken);
        connectionToken = false;
        recorder.permit(permit, cause, viewport);
        if (permit == ScreenMessageGate.Permit.REFUSED) {
            return false;
        }
        return true;
    }

    /**
     * The plug-in app sent a new screen (a surface package): it is told the
     * part to show again, {@code latest}, through the gate like any message.
     * Returns whether it was sent.
     */
    public boolean surfaceArrived(int[] latest, long nowMillis) {
        if (latest == null) {
            return false;
        }
        return send(latest, "surface", nowMillis);
    }

    /**
     * The plug-in app sent a new screen (a surface package); whether it may be
     * placed. Placing one makes Android send the app a transaction, so they
     * are bounded: at most {@link #MAX_SURFACES} in any
     * {@link #SURFACE_WINDOW_MILLIS}.
     */
    public boolean admitSurface(long nowMillis) {
        while (!surfaces.isEmpty() && nowMillis - surfaces.peekFirst() >= SURFACE_WINDOW_MILLIS) {
            surfaces.removeFirst();
        }
        if (surfaces.size() >= MAX_SURFACES) {
            return false;
        }
        surfaces.addLast(nowMillis);
        return true;
    }

    public boolean stopped() {
        return gate.isStopped();
    }
}
