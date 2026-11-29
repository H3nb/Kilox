// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.Graphics. */
public class Graphics {
    public static final int TOP = 16;
    public static final int LEFT = 4;

    Graphics() {}
    public int getClipX() { return 0; }
    public int getClipY() { return 0; }
    public int getClipWidth() { return 0; }
    public int getClipHeight() { return 0; }
    public void clipRect(int x, int y, int width, int height) {}
    public void setClip(int x, int y, int width, int height) {}
    public void translate(int x, int y) {}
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
}
