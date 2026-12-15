// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.Graphics. */
public class Graphics {
    public static final int HCENTER = 1;
    public static final int VCENTER = 2;
    public static final int LEFT = 4;
    public static final int RIGHT = 8;
    public static final int TOP = 16;
    public static final int BOTTOM = 32;
    public static final int BASELINE = 64;
    public static final int SOLID = 0;
    public static final int DOTTED = 1;

    Graphics() {}
    public int getTranslateX() { return 0; }
    public int getTranslateY() { return 0; }
    public int getClipX() { return 0; }
    public int getClipY() { return 0; }
    public int getClipWidth() { return 0; }
    public int getClipHeight() { return 0; }
    public void clipRect(int x, int y, int width, int height) {}
    public void setClip(int x, int y, int width, int height) {}
    public void translate(int x, int y) {}
    public int getColor() { return 0; }
    public void setColor(int rgb) {}
    public void setColor(int red, int green, int blue) {}
    public int getDisplayColor(int color) { return color; }
    public Font getFont() { return null; }
    public void setFont(Font font) {}
    public void fillRect(int x, int y, int width, int height) {}
    public void drawRect(int x, int y, int width, int height) {}
    public void drawLine(int x1, int y1, int x2, int y2) {}
    public void drawChar(char character, int x, int y, int anchor) {}
    public void drawString(String str, int x, int y, int anchor) {}
    public void drawSubstring(String str, int offset, int len, int x, int y, int anchor) {}
    public void drawImage(Image img, int x, int y, int anchor) {}
    public void drawRegion(
        Image src,
        int xSrc,
        int ySrc,
        int width,
        int height,
        int transform,
        int xDest,
        int yDest,
        int anchor
    ) {}
    public void copyArea(
        int xSrc,
        int ySrc,
        int width,
        int height,
        int xDest,
        int yDest,
        int anchor
    ) {}
}
