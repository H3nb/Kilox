// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.lcdui;

import java.util.Hashtable;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Image;

public final class LCDUIUtils {
    private static final Hashtable LISTENERS = new Hashtable();

    private LCDUIUtils() {}

    public static boolean isDisplayActive(Display display) {
        if (display == null) {
            throw new NullPointerException();
        }
        Displayable current = display.getCurrent();
        return current != null && current.isShown();
    }

    public static void setDisplayStateListener(Display display, DisplayStateListener listener) {
        if (display == null) {
            throw new NullPointerException();
        }
        if (listener == null) {
            LISTENERS.remove(display);
        } else {
            LISTENERS.put(display, listener);
        }
    }

    public static void setCurrent(Display display, Displayable nextDisplayable, String promptText) {
        if (display == null) {
            throw new NullPointerException();
        }
        display.setCurrent(nextDisplayable);
    }

    public static void setCurrent(
        Display display,
        Displayable nextDisplayable,
        String promptText,
        Image icon
    ) {
        if (display == null) {
            throw new NullPointerException();
        }
        display.setCurrent(nextDisplayable);
    }

    public static void setCurrentNoWaitForForeground(Display display, Displayable nextDisplayable)
        throws ForegroundUnavailableException {
        if (display == null) {
            throw new NullPointerException();
        }
        display.setCurrent(nextDisplayable);
    }

    public static boolean setObjectTrait(Object target, String traitName, Object value) {
        if (target == null || traitName == null) {
            throw new NullPointerException();
        }
        return false;
    }
}
