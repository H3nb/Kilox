// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui;

public abstract class Displayable {
    Displayable() {
    }

    public native void addCommand(Command command);
    public native void removeCommand(Command command);
    public native void setCommandListener(CommandListener listener);
}
