// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declarations, excluded from the application.
package javax.microedition.lcdui;

public abstract class Displayable {
    Displayable() {}
    public native int getWidth();
    public native int getHeight();
    public native void addCommand(Command command);
    public native void setCommandListener(CommandListener listener);
}
