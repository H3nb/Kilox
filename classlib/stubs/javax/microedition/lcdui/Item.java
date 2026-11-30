// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.Item. */
public abstract class Item {
    public static final int LAYOUT_DEFAULT = 0;
    public static final int LAYOUT_LEFT = 1;
    public static final int LAYOUT_RIGHT = 2;
    public static final int LAYOUT_CENTER = 3;
    public static final int LAYOUT_TOP = 16;
    public static final int LAYOUT_BOTTOM = 32;
    public static final int LAYOUT_VCENTER = 48;
    public static final int LAYOUT_NEWLINE_BEFORE = 256;
    public static final int LAYOUT_NEWLINE_AFTER = 512;
    public static final int LAYOUT_SHRINK = 1024;
    public static final int LAYOUT_EXPAND = 2048;
    public static final int LAYOUT_VSHRINK = 4096;
    public static final int LAYOUT_VEXPAND = 8192;
    public static final int LAYOUT_2 = 16384;

    public static final int PLAIN = 0;
    public static final int HYPERLINK = 1;
    public static final int BUTTON = 2;

    protected Item() {}
    public void setLabel(String label) {}
    public String getLabel() { return null; }
    public int getLayout() { return 0; }
    public void setLayout(int layout) {}
    public void addCommand(Command cmd) {}
    public void removeCommand(Command cmd) {}
    public void setDefaultCommand(Command cmd) {}
    public void setItemCommandListener(ItemCommandListener l) {}
    public void setPreferredSize(int width, int height) {}
    public int getPreferredWidth() { return 0; }
    public int getPreferredHeight() { return 0; }
    public int getMinimumWidth() { return 0; }
    public int getMinimumHeight() { return 0; }
}
