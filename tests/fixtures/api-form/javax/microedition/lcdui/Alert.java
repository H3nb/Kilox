// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public class Alert extends Screen {
    public static final int FOREVER = -2;
    public static final Command DISMISS_COMMAND = null;

    public Alert(String title) {
        super(title);
    }

    public Alert(String title, String alertText, Image alertImage, AlertType alertType) {
        super(title);
    }

    public native String getString();

    public native void setString(String text);

    public native Image getImage();

    public native void setImage(Image image);

    public native AlertType getType();

    public native void setType(AlertType type);

    public native int getTimeout();

    public native void setTimeout(int time);

    public native void addCommand(Command command);

    public native void removeCommand(Command command);

    public native void setCommandListener(CommandListener listener);
}
