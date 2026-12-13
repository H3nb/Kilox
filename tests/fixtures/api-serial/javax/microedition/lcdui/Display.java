// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

import javax.microedition.midlet.MIDlet;

// Compile-only declarations for SerialThreadMidlet.
public class Display {
    public static native Display getDisplay(MIDlet midlet);
    public native void callSerially(Runnable runnable);
}
