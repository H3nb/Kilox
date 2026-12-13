// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.Display. */
public class Display {
    public static final int LIST_ELEMENT = 1;
    public static final int CHOICE_GROUP_ELEMENT = 2;
    public static final int ALERT = 3;

    private Display() {}
    public Displayable getCurrent() { return null; }
    public void setCurrent(Displayable nextDisplayable) {}
    public int getBestImageWidth(int imageType) { return 0; }
    public int getBestImageHeight(int imageType) { return 0; }
}
