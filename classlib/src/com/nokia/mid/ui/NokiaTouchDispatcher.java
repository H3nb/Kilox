// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import com.nokia.mid.ui.multipointtouch.MultipointTouchListener;

/**
 * Internal VM-to-classlib bridge for Nokia multipoint touch and gesture dispatch.
 *
 * All pointer tables and listener registries live on the Java heap so they are
 * deterministic, GC-tracked, and automatically preserved by VM save/load state.
 */
public final class NokiaTouchDispatcher {
    public static final int MAX_POINTERS = 4;

    private static final int[] POINTER_STATES = new int[MAX_POINTERS];
    private static final int[] POINTER_X = new int[MAX_POINTERS];
    private static final int[] POINTER_Y = new int[MAX_POINTERS];
    private static final boolean[] POINTER_SEEN = new boolean[MAX_POINTERS];

    private static MultipointTouchListener[] multipointListeners = new MultipointTouchListener[0];
    private static NokiaGestureSink gestureSink;

    private NokiaTouchDispatcher() {
    }

    public static native boolean nativeIsMultitouchSupported();

    public static native void nativeScheduleGestureTimer(long deadlineMs);

    public static int getMaxPointers() {
        return nativeIsMultitouchSupported() ? MAX_POINTERS : 0;
    }

    public static int getPointerState(int pointerId) {
        if (pointerId < 0 || pointerId >= MAX_POINTERS || !POINTER_SEEN[pointerId]) {
            return 0;
        }
        return POINTER_STATES[pointerId];
    }

    public static int getPointerX(int pointerId) {
        if (pointerId < 0 || pointerId >= MAX_POINTERS || !POINTER_SEEN[pointerId]) {
            return 0;
        }
        return POINTER_X[pointerId];
    }

    public static int getPointerY(int pointerId) {
        if (pointerId < 0 || pointerId >= MAX_POINTERS || !POINTER_SEEN[pointerId]) {
            return 0;
        }
        return POINTER_Y[pointerId];
    }

    public static void addMultipointListener(MultipointTouchListener listener) {
        if (listener == null) {
            return;
        }
        for (int i = 0; i < multipointListeners.length; i++) {
            if (multipointListeners[i] == listener) {
                return;
            }
        }
        MultipointTouchListener[] next = new MultipointTouchListener[multipointListeners.length + 1];
        for (int i = 0; i < multipointListeners.length; i++) {
            next[i] = multipointListeners[i];
        }
        next[multipointListeners.length] = listener;
        multipointListeners = next;
    }

    public static void removeMultipointListener(MultipointTouchListener listener) {
        if (listener == null || multipointListeners.length == 0) {
            return;
        }
        int found = -1;
        for (int i = 0; i < multipointListeners.length; i++) {
            if (multipointListeners[i] == listener) {
                found = i;
                break;
            }
        }
        if (found < 0) {
            return;
        }
        MultipointTouchListener[] next = new MultipointTouchListener[multipointListeners.length - 1];
        int dst = 0;
        for (int i = 0; i < multipointListeners.length; i++) {
            if (i != found) {
                next[dst++] = multipointListeners[i];
            }
        }
        multipointListeners = next;
    }

    public static void setGestureSink(NokiaGestureSink sink) {
        gestureSink = sink;
    }

    /**
     * Entrypoint invoked by the Kilox VM UI scheduler on `DeviceProfile::NokiaTouch`.
     */
    public static void dispatchPointer(
        Object container,
        int pointerId,
        int state,
        int x,
        int y,
        long timeMs
    ) {
        if (pointerId < 0 || pointerId >= MAX_POINTERS) {
            return;
        }
        POINTER_SEEN[pointerId] = true;
        POINTER_STATES[pointerId] = state;
        POINTER_X[pointerId] = x;
        POINTER_Y[pointerId] = y;

        MultipointTouchListener[] snapshot = multipointListeners;
        if (snapshot.length > 0) {
            int[] changed = new int[] { pointerId };
            for (int i = 0; i < snapshot.length; i++) {
                snapshot[i].pointersChanged(changed);
            }
        }

        NokiaGestureSink sink = gestureSink;
        if (sink != null && container != null) {
            sink.onPointer(container, pointerId, state, x, y, timeMs);
        }
    }

    /**
     * Virtual-clock timer entrypoint invoked by the Kilox VM UI scheduler when
     * a scheduled gesture deadline elapses.
     */
    public static void tick(long timeMs) {
        NokiaGestureSink sink = gestureSink;
        if (sink != null) {
            sink.onTick(timeMs);
        }
    }
}
