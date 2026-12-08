// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.aaphost;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Message;
import android.os.Messenger;
import android.os.RemoteException;
import android.os.SystemClock;
import android.util.Log;
import android.view.SurfaceControlViewHost;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;

import java.lang.ref.WeakReference;

import org.androidaudioplugin.AudioPluginViewService;

/**
 * One hosted synthesizer's own screen, shown in MeloPresto Jammer in AAP's
 * (Audio Plugins For Android) "Native View" mode: the plug-in app draws its
 * screen in its own process with Android's {@code SurfaceControlViewHost},
 * and this class shows it in a {@link SurfaceView} that MeloPresto Jammer
 * places on its page.
 *
 * This class speaks the host side of the plug-in app's screen service
 * ({@code org.androidaudioplugin.AudioPluginViewService}) itself, by the
 * Messenger protocol that aap-core 0.12.2 documents as the contract for
 * hosts ({@code docs/GUI_INTERNALS.md}, "Formalized Messenger protocol"),
 * and takes its opcodes and keys from the host library's constants, which
 * the Java compiler copies in. It does not call the host library's own
 * client ({@code AudioPluginSurfaceControlClient}): that client's connect
 * calls need {@code kotlin.coroutines.jvm.internal.SpillingKt}, which the
 * Kotlin standard library MeloPresto Jammer packages (2.0.21) does not have
 * (the host library was built with Kotlin 2.3.20), and load the class
 * {@code AudioPluginViewService}, whose parent class
 * {@code androidx.lifecycle.LifecycleService} MeloPresto Jammer does not
 * package. The first stopped the screen on the emulator ("Failed
 * resolution of: Lkotlin/coroutines/jvm/internal/SpillingKt;"); the second
 * is read from the library's compiled code.
 *
 * The screen is addressed by the instance identifier of the instance that
 * sounds. It is a separate connection to the plug-in app and never calls
 * the plug-in instance, so the thread that owns the instance is untouched.
 * Every method is called on the main thread, and every listener call is
 * made on it. Every type in its public interface is a Java or Android type.
 */
public final class AapSynthScreen implements AutoCloseable {
    /** Told, on the main thread, what happened to the screen. */
    public interface Listener {
        /** The plug-in states the size, in pixels, its screen prefers; {@code 0, 0} when it states none. */
        void onPreferredSize(int width, int height);

        /** The plug-in app's screen arrived and is shown. */
        void onShown();

        /** The plug-in app states the size, in pixels, its screen has laid itself out at. */
        void onContentSize(int width, int height);

        /** The screen could not be shown; {@code reason} says why. */
        void onFailed(String reason);

        /** The plug-in app's screen service went away after it was connected: the app stopped. */
        void onLost();
    }

    /** The Android level from which a plug-in's screen can be shown in another app. */
    public static final int FIRST_ANDROID_LEVEL = Build.VERSION_CODES.R;
    /** The name of the plug-in app's screen service, which every AAP plug-in app with a screen declares. */
    private static final String VIEW_SERVICE = "org.androidaudioplugin.AudioPluginViewService";
    private static final long PREFERRED_SIZE_WAIT_MILLIS = 3000;

    private final Context context;
    private final String packageName;
    private final String pluginId;
    private final int instanceId;
    private final Listener listener;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final SurfaceView surface;
    private final Messenger replies;
    private final ReplyHandler replyHandler;
    private final ScreenMessages messages;

    private Messenger service;
    private boolean bound;
    private boolean closed;
    private boolean preferredAnswered;
    private boolean connectSent;
    private boolean waitingForAttach;
    /** The display the screen was asked for on; -1 until it is asked for. */
    private int connectedDisplayId = -1;
    private int guiSessionId = -1;
    private SurfaceControlViewHost.SurfacePackage surfacePackage;
    /** The last viewport told the plug-in app: {viewport width, height, content width, height, scroll x, y}. */
    private int[] viewport;

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            if (closed) {
                return;
            }
            service = new Messenger(binder);
            askPreferredSize();
            // A viewport asked for before the service answered is connected now.
            if (viewport != null) {
                connectWhenAttached();
            }
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            lost();
        }

        @Override
        public void onBindingDied(ComponentName name) {
            lost();
        }

        @Override
        public void onNullBinding(ComponentName name) {
            fail("the synthesizer app refused the connection to its screen");
        }
    };

    /** Whether this device can show another app's screen inside MeloPresto Jammer. */
    public static boolean deviceCanShowScreens() {
        return Build.VERSION.SDK_INT >= FIRST_ANDROID_LEVEL;
    }

    /**
     * {@code gate} is the page's one count of messages about the screen; it
     * outlives this screen (a screen asked for again, a move to another
     * display), and every viewport message and connection takes a permit
     * from it ({@link ScreenMessages}).
     */
    /** {@link #tell} sent the message. */
    public static final int SENT = 1;
    /** {@link #tell} kept the message, to send with the connection or when the screen arrives. */
    public static final int KEPT = 0;
    /** {@link #tell} sent nothing: the gate refused it, or the screen is closed. */
    public static final int REFUSED = -1;
    /** The reason given to {@link Listener#onFailed} when the app sent too many new screens. */
    public static final String TOO_MANY_SCREENS = "too many new screens";
    /** The reason given to {@link Listener#onFailed} when the page had stopped and a connection had no token. */
    public static final String STOPPED = "the page stopped following the screen's size";

    public AapSynthScreen(Context context, String packageName, String pluginId, int instanceId, ScreenMessageGate gate,
                          boolean connectionToken, Listener listener) {
        this.context = context;
        this.packageName = packageName;
        this.pluginId = pluginId;
        this.instanceId = instanceId;
        this.listener = listener;
        surface = new SurfaceView(context);
        // The plug-in's window is layered above MeloPresto Jammer's, so that touches on it reach it.
        surface.setZOrderOnTop(true);
        // MeloPresto Jammer keeps the key focus, so that the volume keys still reach the button-field
        // after a touch on the synthesizer's screen; touches reach the embedded screen without it.
        // Android hands the key focus to the plug-in's window when it is touched; MeloPresto
        // Jammer's window then loses the focus, and takes it back at once: focusing this view and
        // clearing it again tells Android to move the focus from the embedded window to its host.
        surface.setFocusable(true);
        surface.setFocusableInTouchMode(true);
        surface.getViewTreeObserver().addOnWindowFocusChangeListener(hasFocus -> {
            if (!hasFocus && surfacePackage != null && !closed) {
                main.post(this::takeKeyFocusBack);
            }
        });
        surface.setLayoutParams(new ViewGroup.LayoutParams(1, 1));
        replyHandler = new ReplyHandler(this);
        messages = new ScreenMessages(gate, connectionToken, shown -> send(viewportMessage(shown), false),
                (permit, cause, shown) -> Log.i("JammerSynthGate", permit + " " + cause + ": content " + shown[2] + "x" + shown[3]
                        + ", part " + shown[0] + "x" + shown[1] + " from " + shown[4] + "," + shown[5]));
        replies = new Messenger(replyHandler);
    }

    /**
     * Receives the plug-in app's replies on the main thread. It holds the
     * screen weakly and lets go of it on release: the plug-in app holds the
     * reply channel for as long as it likes, and must not keep the screen, its
     * view and MeloPresto Jammer's activity alive.
     */
    private static final class ReplyHandler extends Handler {
        private WeakReference<AapSynthScreen> screen;

        ReplyHandler(AapSynthScreen screen) {
            super(Looper.getMainLooper());
            this.screen = new WeakReference<>(screen);
        }

        void clear() {
            screen.clear();
        }

        @Override
        public void handleMessage(Message message) {
            AapSynthScreen target = screen.get();
            if (target != null) {
                target.reply(message);
            }
        }
    }

    /** Moves the key focus from the plug-in's window back to MeloPresto Jammer's. */
    private void takeKeyFocusBack() {
        if (closed || surfacePackage == null || !surface.isAttachedToWindow()) {
            return;
        }
        surface.requestFocus();
        surface.clearFocus();
    }

    /** Reads a reply's data; a value under the screen's key that is not a screen is handed on as one that is not. */
    private static ScreenReply.Source sourceOf(Bundle data) {
        return new ScreenReply.Source() {
            @Override
            public boolean has(String key) {
                return data.containsKey(key);
            }

            @Override
            public int getInt(String key, int fallback) {
                return data.getInt(key, fallback);
            }

            @Override
            @SuppressWarnings("deprecation")
            public Object getParcelable(String key) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    Object typed = data.getParcelable(key, SurfaceControlViewHost.SurfacePackage.class);
                    return typed != null || !data.containsKey(key) ? typed : new UnexpectedValue();
                }
                return data.getParcelable(key);
            }
        };
    }

    /** Stands for a value of another class than the protocol states, which the typed read does not return. */
    private static final class UnexpectedValue {
    }

    /** The view that shows the plug-in app's screen; MeloPresto Jammer places it on its page. */
    public View view() {
        return surface;
    }

    /**
     * The display the plug-in app was told to draw the screen for, or -1
     * before it is told. A screen moved to another display is asked for again
     * by the page.
     */
    public int displayId() {
        return connectedDisplayId;
    }

    /** Binds the plug-in app's screen service and asks the size its screen prefers. */
    public void start() {
        if (closed || bound) {
            return;
        }
        if (!deviceCanShowScreens()) {
            fail("this device runs an Android older than 11");
            return;
        }
        Intent intent = new Intent().setClassName(packageName, VIEW_SERVICE);
        boolean refused = false;
        try {
            bound = context.bindService(intent, connection, Context.BIND_AUTO_CREATE);
        } catch (SecurityException notAllowed) {
            bound = false;
            refused = true;
        }
        if (!bound) {
            if (!refused) {
                // Android asks for an unbind even when the bind was refused, or the connection stays registered.
                try {
                    context.unbindService(connection);
                } catch (IllegalArgumentException notRegistered) {
                    // nothing was registered
                }
            }
            fail("the synthesizer app has no screen service that MeloPresto Jammer may connect to");
        }
    }

    /** Asks the size the plug-in's screen prefers; the answer, or {@code 0, 0} after three seconds, comes to the listener once. */
    private void askPreferredSize() {
        Bundle data = new Bundle();
        data.putInt(AudioPluginViewService.MESSAGE_KEY_OPCODE, AudioPluginViewService.OPCODE_GET_PREFERRED_SIZE);
        data.putString(AudioPluginViewService.MESSAGE_KEY_PLUGIN_ID, pluginId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID, instanceId);
        if (send(data, true)) {
            main.postDelayed(() -> answerPreferredSize(0, 0), PREFERRED_SIZE_WAIT_MILLIS);
        }
    }

    private void answerPreferredSize(int width, int height) {
        if (closed || preferredAnswered) {
            return;
        }
        preferredAnswered = true;
        listener.onPreferredSize(width, height);
    }

    /**
     * Sizes and scales the view that shows the plug-in's screen:
     * {@code width} by {@code height} of the pixels the plug-in draws, each
     * drawn {@code scale} pixels of MeloPresto Jammer's page wide. The scale
     * is applied to the view here, so that a screen drawn at another size
     * than the one shown still fits. Tells the plug-in app nothing.
     */
    public void showView(int width, int height, float scale) {
        if (closed || !deviceCanShowScreens()) {
            return;
        }
        surface.setPivotX(0f);
        surface.setPivotY(0f);
        boolean rescaled = surface.getScaleX() != scale || surface.getScaleY() != scale;
        surface.setScaleX(scale);
        surface.setScaleY(scale);
        ViewGroup.LayoutParams params = surface.getLayoutParams();
        if (params.width != width || params.height != height) {
            params.width = width;
            params.height = height;
            surface.setLayoutParams(params);
        } else if (rescaled) {
            // The frame that holds the view bounds it by its scale; it measures it again.
            surface.requestLayout();
        }
    }

    /**
     * Tells the plug-in app to lay its screen out at {@code contentWidth} by
     * {@code contentHeight} of its pixels and to show the
     * {@code viewportWidth} by {@code viewportHeight} of them from
     * ({@code scrollX}, {@code scrollY}). This is the one message that
     * carries a content size; the caller decides whether it is a new size
     * (an ask) or the size the plug-in was last told. The first call asks the
     * plug-in app for its screen, at that content size. Every message takes a
     * permit from the page's gate; {@code cause} is logged with it. Returns
     * false when the gate refused it and nothing was sent; before the screen
     * has arrived the part is kept, and sent, through the gate, when it does.
     */
    public int tell(int viewportWidth, int viewportHeight, int contentWidth, int contentHeight, int scrollX, int scrollY, String cause) {
        if (closed || !deviceCanShowScreens()) {
            return REFUSED;
        }
        viewport = new int[]{viewportWidth, viewportHeight, contentWidth, contentHeight, scrollX, scrollY};
        if (!connectSent) {
            connectWhenAttached();
            return closed ? REFUSED : KEPT;
        }
        if (surfacePackage == null) {
            return KEPT;
        }
        return messages.send(viewport, cause, SystemClock.uptimeMillis()) ? SENT : REFUSED;
    }

    private void connectWhenAttached() {
        if (closed || connectSent || service == null || waitingForAttach) {
            return;
        }
        if (!surface.isAttachedToWindow() || surface.getDisplay() == null) {
            // Wait for the view to be on a window, without asking the main thread again and again.
            waitingForAttach = true;
            surface.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
                @Override
                public void onViewAttachedToWindow(View view) {
                    view.removeOnAttachStateChangeListener(this);
                    waitingForAttach = false;
                    connectWhenAttached();
                }

                @Override
                public void onViewDetachedFromWindow(View view) {
                }
            });
            return;
        }
        int[] shown = viewport;
        if (!messages.connect("connect", shown, SystemClock.uptimeMillis())) {
            fail(STOPPED);
            return;
        }
        Bundle data = new Bundle();
        data.putInt(AudioPluginViewService.MESSAGE_KEY_OPCODE, AudioPluginViewService.OPCODE_CONNECT);
        data.putBinder(AudioPluginViewService.MESSAGE_KEY_HOST_TOKEN, surface.getHostToken());
        connectedDisplayId = surface.getDisplay().getDisplayId();
        data.putInt(AudioPluginViewService.MESSAGE_KEY_DISPLAY_ID, connectedDisplayId);
        data.putString(AudioPluginViewService.MESSAGE_KEY_PLUGIN_ID, pluginId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID, instanceId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_WIDTH, shown[2]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_HEIGHT, shown[3]);
        connectSent = send(data, true);
    }

    private Bundle viewportMessage(int[] shown) {
        Bundle data = new Bundle();
        data.putInt(AudioPluginViewService.MESSAGE_KEY_OPCODE, AudioPluginViewService.OPCODE_CONFIGURE_VIEWPORT);
        data.putString(AudioPluginViewService.MESSAGE_KEY_PLUGIN_ID, pluginId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID, instanceId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_GUI_SESSION_ID, guiSessionId);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_VIEWPORT_WIDTH, shown[0]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_VIEWPORT_HEIGHT, shown[1]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_CONTENT_WIDTH, shown[2]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_CONTENT_HEIGHT, shown[3]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_SCROLL_X, shown[4]);
        data.putInt(AudioPluginViewService.MESSAGE_KEY_SCROLL_Y, shown[5]);
        return data;
    }

    /**
     * One message from the plug-in app's screen service. The message comes
     * from another app, so nothing in it may throw out of here: every read is
     * guarded ({@link ScreenReply}), and a reply that cannot be read fails the
     * screen with a notice and releases what it had taken.
     */
    private void reply(Message message) {
        ScreenReply reply;
        try {
            reply = ScreenReply.read(sourceOf(message.getData()), instanceId, SurfaceControlViewHost.SurfacePackage.class);
        } catch (RuntimeException unreadable) {
            reply = null;
        }
        if (closed) {
            // A screen that arrives after the close is released at once.
            if (reply != null && reply.kind == ScreenReply.Kind.SURFACE) {
                ((SurfaceControlViewHost.SurfacePackage) reply.surfacePackage).release();
            }
            return;
        }
        if (reply == null) {
            fail("the synthesizer app sent a reply that could not be read");
            return;
        }
        switch (reply.kind) {
            case PREFERRED_SIZE:
                answerPreferredSize(reply.width, reply.height);
                return;
            case CONTENT_SIZE:
                listener.onContentSize(reply.width, reply.height);
                return;
            case UNREADABLE:
                fail("the synthesizer app sent a reply MeloPresto Jammer cannot use: " + reply.problem);
                return;
            case IGNORED:
                return;
            case SURFACE:
            default:
                break;
        }
        SurfaceControlViewHost.SurfacePackage arrived = (SurfaceControlViewHost.SurfacePackage) reply.surfacePackage;
        guiSessionId = reply.guiSessionId;
        if (!messages.admitSurface(SystemClock.uptimeMillis())) {
            arrived.release();
            fail(TOO_MANY_SCREENS);
            return;
        }
        SurfaceControlViewHost.SurfacePackage previous = surfacePackage;
        try {
            // The new screen is placed first, and the one it replaces is released after: releasing a package the
            // view still shows makes the platform refuse the next one.
            surface.setChildSurfacePackage(arrived);
            surfacePackage = arrived;
        } catch (RuntimeException refused) {
            arrived.release();
            fail("the synthesizer app's screen could not be placed (" + refused.getClass().getSimpleName() + ")");
            return;
        }
        if (previous != null && previous != arrived) {
            previous.release();
        }
        // The new screen is told the part to show, through the gate like any message.
        messages.surfaceArrived(viewport, SystemClock.uptimeMillis());
        listener.onShown();
    }

    private boolean send(Bundle data, boolean wantsReply) {
        Messenger to = service;
        if (to == null) {
            return false;
        }
        Message message = Message.obtain();
        message.setData(data);
        if (wantsReply) {
            message.replyTo = replies;
        }
        try {
            to.send(message);
            return true;
        } catch (RemoteException gone) {
            lost();
            return false;
        }
    }

    private void fail(String reason) {
        if (closed) {
            return;
        }
        release(false);
        listener.onFailed(reason);
    }

    private void lost() {
        if (closed) {
            return;
        }
        release(false);
        listener.onLost();
    }

    /** Disconnects the screen, releases what it holds and unbinds the plug-in app's screen service. */
    @Override
    public void close() {
        if (closed) {
            return;
        }
        release(true);
    }

    private void release(boolean tellService) {
        closed = true;
        main.removeCallbacksAndMessages(null);
        if (tellService && guiSessionId >= 0) {
            Bundle data = new Bundle();
            data.putInt(AudioPluginViewService.MESSAGE_KEY_OPCODE, AudioPluginViewService.OPCODE_DISCONNECT);
            data.putString(AudioPluginViewService.MESSAGE_KEY_PLUGIN_ID, pluginId);
            data.putInt(AudioPluginViewService.MESSAGE_KEY_INSTANCE_ID, instanceId);
            data.putInt(AudioPluginViewService.MESSAGE_KEY_GUI_SESSION_ID, guiSessionId);
            Messenger to = service;
            if (to != null) {
                Message message = Message.obtain();
                message.setData(data);
                try {
                    to.send(message);
                } catch (RemoteException ignored) {
                    // a plug-in app that has gone cannot be told
                }
            }
        }
        replyHandler.clear();
        if (surfacePackage != null) {
            // The package is taken off the view before it is released, so that a later surface of the
            // view never reaches a released package (Android 11 throws then).
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                try {
                    surface.clearChildSurfacePackage();
                } catch (RuntimeException ignored) {
                    // the view is removed below in any case
                }
            }
            if (surface.getParent() instanceof ViewGroup) {
                ((ViewGroup) surface.getParent()).removeView(surface);
            }
            surfacePackage.release();
            surfacePackage = null;
        }
        service = null;
        if (bound) {
            bound = false;
            try {
                context.unbindService(connection);
            } catch (IllegalArgumentException alreadyGone) {
                // the binding had already ended
            }
        }
    }
}
