// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

import com.nokia.mid.ui.NokiaTouchDispatcher;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.CustomItem;

/**
 * Clean-room Nokia UI 1.6–2.0 GestureRegistrationManager.
 */
public class GestureRegistrationManager {
    public static final int MAX_SUPPORTED_GESTURE_INTERACTIVE_ZONES = 16;

    private static GestureContainerEntry[] entries = new GestureContainerEntry[0];
    private static boolean sinkInstalled;

    private GestureRegistrationManager() {
    }

    public static boolean register(Object container, GestureInteractiveZone gestureInteractiveZone) {
        validateContainer(container);
        if (gestureInteractiveZone == null) {
            throw new IllegalArgumentException();
        }
        if (!NokiaTouchDispatcher.nativeIsMultitouchSupported()) {
            return false;
        }
        ensureSinkInstalled();
        GestureContainerEntry entry = getOrCreateEntry(container);
        return entry.addZone(gestureInteractiveZone, MAX_SUPPORTED_GESTURE_INTERACTIVE_ZONES);
    }

    public static void unregister(Object container, GestureInteractiveZone gestureInteractiveZone) {
        validateContainer(container);
        if (gestureInteractiveZone == null) {
            throw new IllegalArgumentException();
        }
        GestureContainerEntry entry = findEntry(container);
        if (entry != null) {
            entry.removeZone(gestureInteractiveZone);
        }
    }

    public static void unregisterAll(Object container) {
        validateContainer(container);
        GestureContainerEntry entry = findEntry(container);
        if (entry != null) {
            entry.clearZones();
        }
    }

    public static void setListener(Object container, GestureListener listener) {
        validateContainer(container);
        ensureSinkInstalled();
        GestureContainerEntry entry = getOrCreateEntry(container);
        entry.listener = listener;
        if (listener != null && NokiaTouchDispatcher.nativeIsMultitouchSupported()) {
            if (entry.defaultZone == null) {
                entry.defaultZone = new GestureInteractiveZone(GestureInteractiveZone.GESTURE_ALL);
            }
            entry.defaultZoneActive = true;
        }
    }

    public static GestureInteractiveZone getInteractiveZone(Object container) {
        if (container == null || !NokiaTouchDispatcher.nativeIsMultitouchSupported()) {
            return null;
        }
        GestureContainerEntry entry = findEntry(container);
        return entry == null ? null : entry.defaultZone;
    }

    static GestureContainerEntry findEntry(Object container) {
        for (int i = 0; i < entries.length; i++) {
            if (entries[i].container == container) {
                return entries[i];
            }
        }
        return null;
    }

    private static GestureContainerEntry getOrCreateEntry(Object container) {
        GestureContainerEntry existing = findEntry(container);
        if (existing != null) {
            return existing;
        }
        GestureContainerEntry created = new GestureContainerEntry(container);
        GestureContainerEntry[] next = new GestureContainerEntry[entries.length + 1];
        for (int i = 0; i < entries.length; i++) {
            next[i] = entries[i];
        }
        next[entries.length] = created;
        entries = next;
        return created;
    }

    private static void ensureSinkInstalled() {
        if (!sinkInstalled) {
            sinkInstalled = true;
            NokiaTouchDispatcher.setGestureSink(new GestureRecognizer());
        }
    }

    private static void validateContainer(Object container) {
        if (container == null) {
            throw new IllegalArgumentException();
        }
        if (!(container instanceof Canvas) && !(container instanceof CustomItem)) {
            throw new IllegalArgumentException();
        }
    }
}
