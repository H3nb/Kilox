// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui;

import javax.microedition.midlet.MIDlet;

public class Display {
    private Display() {
    }

    public static native Display getDisplay(MIDlet midlet);

    public native Displayable getCurrent();

    public native void setCurrent(Displayable displayable);

    public native void setCurrent(Alert alert, Displayable nextDisplayable);
}
