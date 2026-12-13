// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations; excluded from fixture JARs.
package javax.microedition.lcdui;

import javax.microedition.midlet.MIDlet;

public class Display {
    private Display() {
    }

    public static native Display getDisplay(MIDlet midlet);
    public native void callSerially(Runnable runnable);
    public native Displayable getCurrent();
    public native void setCurrent(Displayable displayable);
}
