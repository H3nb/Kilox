// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Clean-room Nokia GestureInteractiveZone stub.
 */
public class GestureInteractiveZone {
    public static final int GESTURE_TAP = 0x0001;
    public static final int GESTURE_LONG_PRESS = 0x0002;
    public static final int GESTURE_DRAG = 0x0004;
    public static final int GESTURE_DROP = 0x0008;
    public static final int GESTURE_FLICK = 0x0010;
    public static final int GESTURE_LONG_PRESS_REPEATED = 0x0020;
    public static final int GESTURE_PINCH = 0x0040;
    public static final int GESTURE_DOUBLE_TAP = 0x0080;
    public static final int GESTURE_RECOGNITION_START = 0x4000;
    public static final int GESTURE_RECOGNITION_END = 0x8000;
    public static final int GESTURE_ALL = 0xFFFF;

    private int gestures;
    private int x;
    private int y;
    private int width;
    private int height;

    public GestureInteractiveZone(int gestures) {
        this.gestures = gestures;
    }

    public GestureInteractiveZone(int gestures, int timeInterval) {
        this.gestures = gestures;
    }

    public void setRectangle(int x, int y, int width, int height) {
        this.x = x;
        this.y = y;
        this.width = width;
        this.height = height;
    }

    public int getX() { return x; }
    public int getY() { return y; }
    public int getWidth() { return width; }
    public int getHeight() { return height; }
    public int getGestures() { return gestures; }
    public void setGestures(int gestures) { this.gestures = gestures; }

    public static boolean isSupported(int gestureEventIdentity) {
        return false;
    }
}
