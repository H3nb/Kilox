// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.multipointtouch;

import com.nokia.mid.ui.NokiaTouchDispatcher;

/**
 * Clean-room Nokia UI 1.6–2.0 MultipointTouch API.
 */
public class MultipointTouch {
    public static final int POINTER_PRESSED = 1;
    public static final int POINTER_RELEASED = 2;
    public static final int POINTER_DRAGGED = 3;

    private static final MultipointTouch INSTANCE = new MultipointTouch();

    private MultipointTouch() {
    }

    public static MultipointTouch getInstance() {
        return INSTANCE;
    }

    public void addMultipointTouchListener(MultipointTouchListener listener) {
        NokiaTouchDispatcher.addMultipointListener(listener);
    }

    public void removeMultipointTouchListener(MultipointTouchListener listener) {
        NokiaTouchDispatcher.removeMultipointListener(listener);
    }

    public static int getMaxPointers() {
        return NokiaTouchDispatcher.getMaxPointers();
    }

    public static int getState(int pointerId) {
        return NokiaTouchDispatcher.getPointerState(pointerId);
    }

    public static int getX(int pointerId) {
        return NokiaTouchDispatcher.getPointerX(pointerId);
    }

    public static int getY(int pointerId) {
        return NokiaTouchDispatcher.getPointerY(pointerId);
    }
}
