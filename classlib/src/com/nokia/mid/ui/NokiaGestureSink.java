// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui;

/**
 * Internal sink interface bridging VM pointer events from {@link NokiaTouchDispatcher}
 * to the Nokia gestures package without introducing nested class files.
 */
public interface NokiaGestureSink {
    void onPointer(Object container, int pointerId, int state, int x, int y, long timeMs);

    void onTick(long timeMs);
}
