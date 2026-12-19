// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui.gestures;

/**
 * Clean-room Nokia GestureListener interface.
 */
public interface GestureListener {
    void gestureAction(Object container, GestureInteractiveZone gestureInteractiveZone,
            GestureEvent gestureEvent);
}
