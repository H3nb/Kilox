// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

public final class VirtualKeyboard {
    public static final int CUSTOM_KEYBOARD = 1;
    public static final int SYSTEM_KEYBOARD = 2;
    public static final int VKB_MODE_NUMERIC = 1;
    public static final int VKB_MODE_ALPHA = 2;

    private static KeyboardVisibilityListener listener;

    private VirtualKeyboard() {}

    public static boolean isVisible() {
        return false;
    }

    public static int getXPosition() {
        return 0;
    }

    public static int getYPosition() {
        return 0;
    }

    public static int getWidth() {
        return 0;
    }

    public static int getHeight() {
        return 0;
    }

    public static void hideOpenKeypadCommand(boolean hide) {}

    public static void suppressSizeChanged(boolean suppress) {}

    public static void setVisibilityListener(KeyboardVisibilityListener l) {
        listener = l;
    }
}
