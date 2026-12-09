// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.lcdui;

import javax.microedition.lcdui.Display;

public interface DisplayStateListener {
    void displayActive(Display display);

    void displayInactive(Display display);
}
