// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Clean-room Nokia GestureRegistrationManager stub.
 */
public class GestureRegistrationManager {
    private GestureRegistrationManager() {
    }

    public static boolean register(Object container, GestureInteractiveZone zone) {
        return false;
    }

    public static void unregister(Object container, GestureInteractiveZone zone) {
    }

    public static void unregisterAll(Object container) {
    }

    public static void setListener(Object container, GestureListener listener) {
    }

    public static GestureInteractiveZone getInteractiveZone(Object container, int x, int y) {
        return null;
    }
}
