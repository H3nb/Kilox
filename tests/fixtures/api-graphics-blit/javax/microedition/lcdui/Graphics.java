// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations; excluded from fixture archives.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void fillRect(int x, int y, int width, int height);
    public native void setColor(int rgb);
    public native int getColor();
    public native void translate(int x, int y);
    public native int getTranslateX();
    public native int getTranslateY();
    public native void setClip(int x, int y, int width, int height);
    public native int getClipWidth();
    public native int getClipHeight();
    public native void drawImage(Image source, int x, int y, int anchor);
    public native void drawRegion(Image source, int x, int y, int width, int height, int transform, int destinationX, int destinationY, int anchor);
    public native void copyArea(int x, int y, int width, int height, int destinationX, int destinationY, int anchor);
    public native void drawRGB(int[] pixels, int offset, int scanlength, int x, int y, int width, int height, boolean processAlpha);
}
