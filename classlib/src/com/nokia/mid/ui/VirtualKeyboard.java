// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI 1.4+ VirtualKeyboard state and visibility notifications.
 *
 * State lives on the Java heap so save/load snapshots preserve visibility,
 * bounds, and registered listeners deterministically.
 */
public final class VirtualKeyboard {
    public static final int CUSTOM_KEYBOARD = 1;
    public static final int SYSTEM_KEYBOARD = 2;
    public static final int VKB_MODE_NUMERIC = 1;
    public static final int VKB_MODE_ALPHA = 2;

    private static KeyboardVisibilityListener listener;
    private static boolean visible;
    private static int xPosition;
    private static int yPosition;
    private static int width;
    private static int height;
    private static boolean openKeypadCommandHidden;
    private static boolean sizeChangedSuppressed;

    private VirtualKeyboard() {}

    public static boolean isVisible() {
        return visible;
    }

    public static int getXPosition() {
        return visible ? xPosition : 0;
    }

    public static int getYPosition() {
        return visible ? yPosition : 0;
    }

    public static int getWidth() {
        return visible ? width : 0;
    }

    public static int getHeight() {
        return visible ? height : 0;
    }

    public static void hideOpenKeypadCommand(boolean hide) {
        openKeypadCommandHidden = hide;
    }

    public static void suppressSizeChanged(boolean suppress) {
        sizeChangedSuppressed = suppress;
    }

    public static void setVisibilityListener(KeyboardVisibilityListener l) {
        listener = l;
    }

    static boolean isOpenKeypadCommandHidden() {
        return openKeypadCommandHidden;
    }

    static boolean isSizeChangedSuppressed() {
        return sizeChangedSuppressed;
    }

    static void syncFocus(TextEditor focusedEditor) {
        boolean shouldShow = focusedEditor != null
            && focusedEditor.hasFocus()
            && focusedEditor.isVisible()
            && focusedEditor.isEditable()
            && focusedEditor.getParent() != null
            && CanvasItemRegistry.nativeIsParentShown(focusedEditor.getParent());
        if (shouldShow) {
            int packed = CanvasItemRegistry.nativeGetScreenSize();
            int screenW = (packed >>> 16) & 0xFFFF;
            int screenH = packed & 0xFFFF;
            if (screenW <= 0) {
                screenW = 240;
            }
            if (screenH <= 0) {
                screenH = 320;
            }
            int kbH = screenH / 3;
            if (kbH < 40 && screenH >= 40) {
                kbH = 40;
            }
            int maxH = screenH / 2;
            if (maxH > 0 && kbH > maxH) {
                kbH = maxH;
            }
            if (kbH < 1) {
                kbH = 1;
            }
            xPosition = 0;
            width = screenW;
            height = kbH;
            yPosition = screenH - kbH;
            if (!visible) {
                visible = true;
                KeyboardVisibilityListener l = listener;
                if (l != null) {
                    l.showNotify(SYSTEM_KEYBOARD);
                }
            }
        } else if (visible) {
            visible = false;
            xPosition = 0;
            yPosition = 0;
            width = 0;
            height = 0;
            KeyboardVisibilityListener l = listener;
            if (l != null) {
                l.hideNotify(SYSTEM_KEYBOARD);
            }
        }
    }
}
