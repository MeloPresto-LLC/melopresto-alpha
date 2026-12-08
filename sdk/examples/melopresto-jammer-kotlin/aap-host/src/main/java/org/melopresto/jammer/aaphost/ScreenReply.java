// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.aaphost;

import org.androidaudioplugin.AudioPluginViewService;

/**
 * One reply from a plug-in app's screen service, read without trusting it.
 * The reply comes from another app, so every read is guarded: a value that
 * cannot be read, or that is of another kind than the protocol states, makes
 * the reply {@link Kind#UNREADABLE} instead of throwing on MeloPresto
 * Jammer's main thread. The reads go through {@link Source}, so that the
 * rule is tested without Android; the keys are the host library's constants,
 * which the Java compiler copies in.
 */
public final class ScreenReply {
    /** Where a reply's values are read from: the message's data, or a test's stand-in. */
    public interface Source {
        boolean has(String key);

        int getInt(String key, int fallback);

        /** The value under {@code key}, or null; it may be of any class, and it may throw. */
        Object getParcelable(String key);
    }

    public enum Kind {
        /** The size the plug-in's screen prefers: {@link #width} by {@link #height}. */
        PREFERRED_SIZE,
        /** The size the plug-in's screen has laid itself out at: {@link #width} by {@link #height}. */
        CONTENT_SIZE,
        /** The plug-in app's screen: {@link #surfacePackage}, with {@link #guiSessionId}. */
        SURFACE,
        /** A reply about another instance, a request for focus, or a connect reply without a screen. */
        IGNORED,
        /** A reply that could not be read, or whose screen is of another kind; {@link #problem} says why. */
        UNREADABLE,
    }

    public final Kind kind;
    public final int width;
    public final int height;
    public final int guiSessionId;
    /** The screen, already checked to be of the class asked for; null unless {@link Kind#SURFACE}. */
    public final Object surfacePackage;
    public final String problem;

    private ScreenReply(Kind kind, int width, int height, int guiSessionId, Object surfacePackage, String problem) {
        this.kind = kind;
        this.width = width;
        this.height = height;
        this.guiSessionId = guiSessionId;
        this.surfacePackage = surfacePackage;
        this.problem = problem;
    }

    private static ScreenReply of(Kind kind) {
        return new ScreenReply(kind, 0, 0, -1, null, null);
    }

    /**
     * Reads one reply meant for {@code instanceId}. {@code packageClass} is
     * the class a screen must be ({@code SurfaceControlViewHost.SurfacePackage}
     * in MeloPresto Jammer). Never throws.
     */
    public static ScreenReply read(Source source, int instanceId, Class<?> packageClass) {
        try {
            if (source.has(AudioPluginViewService.MESSAGE_KEY_PREFERRED_WIDTH)) {
                return new ScreenReply(Kind.PREFERRED_SIZE,
                        source.getInt(AudioPluginViewService.MESSAGE_KEY_PREFERRED_WIDTH, 0),
                        source.getInt(AudioPluginViewService.MESSAGE_KEY_PREFERRED_HEIGHT, 0), -1, null, null);
            }
            if (source.has(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID)
                    && source.getInt(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID, -1) != instanceId) {
                return of(Kind.IGNORED);
            }
            int opcode = source.getInt(AudioPluginViewService.MESSAGE_KEY_OPCODE, AudioPluginViewService.OPCODE_CONNECT);
            if (opcode == AudioPluginViewService.OPCODE_CONTENT_SIZE_CHANGED) {
                return new ScreenReply(Kind.CONTENT_SIZE,
                        source.getInt(AudioPluginViewService.MESSAGE_KEY_CONTENT_WIDTH, 0),
                        source.getInt(AudioPluginViewService.MESSAGE_KEY_CONTENT_HEIGHT, 0), -1, null, null);
            }
            if (opcode != AudioPluginViewService.OPCODE_CONNECT) {
                return of(Kind.IGNORED); // a request for focus: MeloPresto Jammer keeps the key focus
            }
            Object arrived = source.getParcelable(AudioPluginViewService.MESSAGE_KEY_SURFACE_PACKAGE);
            if (arrived == null) {
                return of(Kind.IGNORED);
            }
            if (!packageClass.isInstance(arrived)) {
                return new ScreenReply(Kind.UNREADABLE, 0, 0, -1, null,
                        "its screen was a " + arrived.getClass().getSimpleName() + ", not a screen");
            }
            int session = source.getInt(AudioPluginViewService.MESSAGE_KEY_GUI_SESSION_ID,
                    source.getInt(AudioPluginViewService.LEGACY_MESSAGE_KEY_GUI_SESSION_ID, -1));
            return new ScreenReply(Kind.SURFACE, 0, 0, session, arrived, null);
        } catch (RuntimeException unreadable) {
            String why = unreadable.getMessage() != null ? unreadable.getMessage() : unreadable.getClass().getSimpleName();
            return new ScreenReply(Kind.UNREADABLE, 0, 0, -1, null, "its reply could not be read (" + why + ")");
        }
    }
}
