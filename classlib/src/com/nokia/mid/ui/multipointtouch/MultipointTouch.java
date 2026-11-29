// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.multipointtouch;

/**
 * Clean-room Nokia MultipointTouch singleton stub.
 */
public class MultipointTouch {
    public static final int POINTER_PRESSED = 1;
    public static final int POINTER_DRAGGED = 2;
    public static final int POINTER_RELEASED = 4;

    private static final MultipointTouch INSTANCE = new MultipointTouch();

    private MultipointTouch() {
    }

    public static MultipointTouch getInstance() {
        return INSTANCE;
    }

    public void addMultipointTouchListener(MultipointTouchListener listener) {
    }

    public void removeMultipointTouchListener(MultipointTouchListener listener) {
    }

    public int getState(int pointerId) {
        return 0;
    }

    public int getX(int pointerId) {
        return 0;
    }

    public int getY(int pointerId) {
        return 0;
    }
}
