// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui.lcdui;

import javax.microedition.lcdui.Display;

public interface DisplayStateListener {
    void displayActive(Display display);

    void displayInactive(Display display);
}
