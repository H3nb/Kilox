// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.CustomItem;

/**
 * Clean-room Nokia UI 1.6 TactileFeedback API backed by host DeviceFeedback.
 *
 * Registered feedback areas live on the Java heap so save/load snapshots
 * preserve hit-test regions and priority order deterministically.
 */
public class TactileFeedback {
    public static final int FEEDBACK_STYLE_BASIC = 1;
    public static final int FEEDBACK_STYLE_SENSITIVE = 2;

    private static Object[] areaOwners = new Object[0];
    private static int[] areaIds = new int[0];
    private static int[] areaXs = new int[0];
    private static int[] areaYs = new int[0];
    private static int[] areaWs = new int[0];
    private static int[] areaHs = new int[0];
    private static int[] areaStyles = new int[0];
    private static int areaCount;

    public TactileFeedback() {}

    private static native boolean nativeIsTouchFeedbackSupported();

    private static native void nativeDirectFeedback(int style);

    public boolean isTouchFeedbackSupported() {
        return nativeIsTouchFeedbackSupported();
    }

    public void directFeedback(int style) {
        validateStyle(style);
        nativeDirectFeedback(style);
    }

    public void registerFeedbackArea(
            Object uiObject,
            int areaId,
            int x,
            int y,
            int width,
            int height,
            int feedbackStyle) {
        if (uiObject == null) {
            throw new NullPointerException();
        }
        if (!(uiObject instanceof Canvas) && !(uiObject instanceof CustomItem)) {
            throw new IllegalArgumentException();
        }
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException();
        }
        validateStyle(feedbackStyle);

        int existing = findArea(uiObject, areaId);
        if (existing >= 0) {
            areaXs[existing] = x;
            areaYs[existing] = y;
            areaWs[existing] = width;
            areaHs[existing] = height;
            areaStyles[existing] = feedbackStyle;
            CanvasItemRegistry.syncOverlayActive();
            return;
        }

        ensureCapacity(areaCount + 1);
        int idx = areaCount++;
        areaOwners[idx] = uiObject;
        areaIds[idx] = areaId;
        areaXs[idx] = x;
        areaYs[idx] = y;
        areaWs[idx] = width;
        areaHs[idx] = height;
        areaStyles[idx] = feedbackStyle;
        CanvasItemRegistry.syncOverlayActive();
    }

    public void unregisterFeedbackArea(Object uiObject, int areaId) {
        if (uiObject == null) {
            throw new NullPointerException();
        }
        int found = findArea(uiObject, areaId);
        if (found < 0) {
            return;
        }
        for (int i = found + 1; i < areaCount; i++) {
            areaOwners[i - 1] = areaOwners[i];
            areaIds[i - 1] = areaIds[i];
            areaXs[i - 1] = areaXs[i];
            areaYs[i - 1] = areaYs[i];
            areaWs[i - 1] = areaWs[i];
            areaHs[i - 1] = areaHs[i];
            areaStyles[i - 1] = areaStyles[i];
        }
        areaCount--;
        areaOwners[areaCount] = null;
        CanvasItemRegistry.syncOverlayActive();
    }

    public void moveFeedbackAreaToFirstPriority(Object uiObject, int areaId) {
        if (uiObject == null) {
            throw new NullPointerException();
        }
        int found = findArea(uiObject, areaId);
        if (found <= 0) {
            return;
        }
        Object owner = areaOwners[found];
        int id = areaIds[found];
        int x = areaXs[found];
        int y = areaYs[found];
        int w = areaWs[found];
        int h = areaHs[found];
        int style = areaStyles[found];
        for (int i = found; i > 0; i--) {
            areaOwners[i] = areaOwners[i - 1];
            areaIds[i] = areaIds[i - 1];
            areaXs[i] = areaXs[i - 1];
            areaYs[i] = areaYs[i - 1];
            areaWs[i] = areaWs[i - 1];
            areaHs[i] = areaHs[i - 1];
            areaStyles[i] = areaStyles[i - 1];
        }
        areaOwners[0] = owner;
        areaIds[0] = id;
        areaXs[0] = x;
        areaYs[0] = y;
        areaWs[0] = w;
        areaHs[0] = h;
        areaStyles[0] = style;
    }

    public void removeFeedbackForComponent(Object uiObject) {
        if (uiObject == null) {
            throw new NullPointerException();
        }
        int dst = 0;
        for (int i = 0; i < areaCount; i++) {
            if (areaOwners[i] != uiObject) {
                if (dst != i) {
                    areaOwners[dst] = areaOwners[i];
                    areaIds[dst] = areaIds[i];
                    areaXs[dst] = areaXs[i];
                    areaYs[dst] = areaYs[i];
                    areaWs[dst] = areaWs[i];
                    areaHs[dst] = areaHs[i];
                    areaStyles[dst] = areaStyles[i];
                }
                dst++;
            }
        }
        for (int i = dst; i < areaCount; i++) {
            areaOwners[i] = null;
        }
        areaCount = dst;
        CanvasItemRegistry.syncOverlayActive();
    }

    static boolean hasRegisteredAreas() {
        return areaCount > 0;
    }

    static void onPointerPressed(Object parent, int x, int y) {
        if (parent == null || areaCount == 0) {
            return;
        }
        for (int i = 0; i < areaCount; i++) {
            if (areaOwners[i] != parent) {
                continue;
            }
            int ax = areaXs[i];
            int ay = areaYs[i];
            if (x >= ax && y >= ay && x < ax + areaWs[i] && y < ay + areaHs[i]) {
                nativeDirectFeedback(areaStyles[i]);
                return;
            }
        }
    }

    private static void validateStyle(int style) {
        if (style != FEEDBACK_STYLE_BASIC && style != FEEDBACK_STYLE_SENSITIVE) {
            throw new IllegalArgumentException();
        }
    }

    private static int findArea(Object uiObject, int areaId) {
        for (int i = 0; i < areaCount; i++) {
            if (areaOwners[i] == uiObject && areaIds[i] == areaId) {
                return i;
            }
        }
        return -1;
    }

    private static void ensureCapacity(int needed) {
        if (areaOwners.length >= needed) {
            return;
        }
        int cap = areaOwners.length == 0 ? 4 : areaOwners.length * 2;
        while (cap < needed) {
            cap *= 2;
        }
        Object[] nextOwners = new Object[cap];
        int[] nextIds = new int[cap];
        int[] nextXs = new int[cap];
        int[] nextYs = new int[cap];
        int[] nextWs = new int[cap];
        int[] nextHs = new int[cap];
        int[] nextStyles = new int[cap];
        for (int i = 0; i < areaCount; i++) {
            nextOwners[i] = areaOwners[i];
            nextIds[i] = areaIds[i];
            nextXs[i] = areaXs[i];
            nextYs[i] = areaYs[i];
            nextWs[i] = areaWs[i];
            nextHs[i] = areaHs[i];
            nextStyles[i] = areaStyles[i];
        }
        areaOwners = nextOwners;
        areaIds = nextIds;
        areaXs = nextXs;
        areaYs = nextYs;
        areaWs = nextWs;
        areaHs = nextHs;
        areaStyles = nextStyles;
    }
}
