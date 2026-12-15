// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI ElementListener (OS-specific CategoryBar stub boundary).
 */
public interface ElementListener {
    int BACK = -1;

    void notifyElementSelected(CategoryBar bar, int selectedIndex);
}
