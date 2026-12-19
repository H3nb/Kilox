// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui.multipointtouch;

/**
 * Clean-room Nokia MultipointTouchListener interface.
 */
public interface MultipointTouchListener {
    void pointersChanged(int[] pointerIds);
}
