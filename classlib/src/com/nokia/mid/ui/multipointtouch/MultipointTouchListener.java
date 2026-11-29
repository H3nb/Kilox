// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.multipointtouch;

/**
 * Clean-room Nokia MultipointTouchListener interface.
 */
public interface MultipointTouchListener {
    void pointersChanged(int[] pointerIds);
}
