// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

import com.nokia.mid.ui.NokiaTouchDispatcher;

/**
 * Clean-room Nokia UI 1.6–2.0 GestureInteractiveZone.
 */
public class GestureInteractiveZone {
    public static final int GESTURE_TAP = 0x0001;
    public static final int GESTURE_LONG_PRESS = 0x0002;
    public static final int GESTURE_DRAG = 0x0004;
    public static final int GESTURE_DROP = 0x0008;
    public static final int GESTURE_FLICK = 0x0010;
    public static final int GESTURE_LONG_PRESS_REPEATED = 0x0020;
    public static final int GESTURE_PINCH = 0x0040;
    public static final int GESTURE_RECOGNITION_START = 0x4000;
    public static final int GESTURE_RECOGNITION_END = 0x8000;
    public static final int GESTURE_ALL = 0xC07F;

    private static final int DEFAULT_LONG_PRESS_MS = 600;

    static final int SUPPORTED_GESTURES =
        GESTURE_TAP
        | GESTURE_LONG_PRESS
        | GESTURE_DRAG
        | GESTURE_DROP
        | GESTURE_FLICK
        | GESTURE_LONG_PRESS_REPEATED
        | GESTURE_PINCH
        | GESTURE_RECOGNITION_START
        | GESTURE_RECOGNITION_END;

    private int gestures;
    private int x;
    private int y;
    private int width;
    private int height;
    private int longPressTimeInterval;

    public GestureInteractiveZone(int gestures) {
        this(gestures, DEFAULT_LONG_PRESS_MS);
    }

    public GestureInteractiveZone(int gestures, int timeInterval) {
        if ((gestures & GESTURE_ALL) == 0) {
            throw new IllegalArgumentException();
        }
        if (timeInterval < 0) {
            throw new IllegalArgumentException();
        }
        this.gestures = gestures & SUPPORTED_GESTURES;
        this.longPressTimeInterval = timeInterval;
    }

    public void setRectangle(int x, int y, int width, int height) {
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException();
        }
        this.x = x;
        this.y = y;
        this.width = width;
        this.height = height;
    }

    public int getX() {
        return this.x;
    }

    public int getY() {
        return this.y;
    }

    public int getWidth() {
        return this.width;
    }

    public int getHeight() {
        return this.height;
    }

    public int getGestures() {
        return this.gestures;
    }

    public void setGestures(int gestures) {
        if ((gestures & GESTURE_ALL) == 0) {
            throw new IllegalArgumentException();
        }
        this.gestures = gestures & SUPPORTED_GESTURES;
    }

    public int getLongPressTimeInterval() {
        return this.longPressTimeInterval;
    }

    public void setLongPressTimeInterval(int timeInterval) {
        if (timeInterval < 0) {
            throw new IllegalArgumentException();
        }
        this.longPressTimeInterval = timeInterval;
    }

    public static boolean isSupported(int gestureEventIdentity) {
        if (!NokiaTouchDispatcher.nativeIsMultitouchSupported()) {
            return false;
        }
        if (gestureEventIdentity == 0) {
            return false;
        }
        return (gestureEventIdentity & ~SUPPORTED_GESTURES) == 0;
    }

    boolean hasRectangle() {
        return this.width > 0 && this.height > 0;
    }

    boolean contains(int px, int py) {
        if (!hasRectangle()) {
            return true;
        }
        return px >= this.x
            && py >= this.y
            && px < this.x + this.width
            && py < this.y + this.height;
    }
}
