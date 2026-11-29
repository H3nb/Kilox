// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Clean-room Nokia GestureListener interface.
 */
public interface GestureListener {
    void gestureAction(Object container, GestureInteractiveZone gestureInteractiveZone,
            GestureEvent gestureEvent);
}
