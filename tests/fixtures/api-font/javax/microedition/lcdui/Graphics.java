// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations, excluded from fixtures.
package javax.microedition.lcdui;

public class Graphics {
    public static final int HCENTER = 1, VCENTER = 2, LEFT = 4, RIGHT = 8;
    public static final int TOP = 16, BOTTOM = 32, BASELINE = 64;
    private Graphics() {}
    public native void setColor(int rgb);
    public native void translate(int x, int y);
    public native void setClip(int x, int y, int width, int height);
    public native Font getFont();
    public native void setFont(Font font);
    public native void drawChar(char ch, int x, int y, int anchor);
    public native void drawChars(char[] text, int offset, int length, int x, int y, int anchor);
    public native void drawString(String text, int x, int y, int anchor);
    public native void drawSubstring(String text, int offset, int length, int x, int y, int anchor);
}
