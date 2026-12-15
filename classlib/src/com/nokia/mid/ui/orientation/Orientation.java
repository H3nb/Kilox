// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.orientation;

import java.util.Vector;

public final class Orientation {
    public static final int ORIENTATION_PORTRAIT = 1;
    public static final int ORIENTATION_PORTRAIT_180 = 2;
    public static final int ORIENTATION_LANDSCAPE = 3;
    public static final int ORIENTATION_LANDSCAPE_180 = 4;

    private static final Vector LISTENERS = new Vector();

    private Orientation() {}

    private static native int nativeGetDisplayOrientation();
    private static native void nativeSetAppOrientation(int newAppOrientation);

    public static int getDisplayOrientation() {
        return nativeGetDisplayOrientation();
    }

    public static int getAppOrientation() {
        return nativeGetDisplayOrientation();
    }

    public static void setAppOrientation(int newAppOrientation) {
        if (newAppOrientation != ORIENTATION_PORTRAIT
            && newAppOrientation != ORIENTATION_PORTRAIT_180
            && newAppOrientation != ORIENTATION_LANDSCAPE
            && newAppOrientation != ORIENTATION_LANDSCAPE_180) {
            throw new IllegalArgumentException();
        }
        nativeSetAppOrientation(newAppOrientation);
    }

    static void dispatchOrientationChanged(int newOrientation) {
        int count = LISTENERS.size();
        if (count == 0) {
            return;
        }
        OrientationListener[] snapshot = new OrientationListener[count];
        for (int i = 0; i < count; i++) {
            snapshot[i] = (OrientationListener) LISTENERS.elementAt(i);
        }
        for (int i = 0; i < count; i++) {
            snapshot[i].displayOrientationChanged(newOrientation);
        }
    }

    public static void addOrientationListener(OrientationListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        if (!LISTENERS.contains(listener)) {
            LISTENERS.addElement(listener);
        }
    }

    public static void removeOrientationListener(OrientationListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        LISTENERS.removeElement(listener);
    }
}
