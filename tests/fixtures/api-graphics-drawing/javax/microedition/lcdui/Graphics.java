// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations; excluded from fixture archives.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void fillRect(int x, int y, int width, int height);
    public native void fillRoundRect(int x, int y, int width, int height, int arcWidth, int arcHeight);
    public native void drawLine(int x1, int y1, int x2, int y2);
    public native void drawRect(int x, int y, int width, int height);
    public native void fillTriangle(int x1, int y1, int x2, int y2, int x3, int y3);
    public native void setColor(int rgb);
    public native int getColor();
    public native void translate(int x, int y);
    public native int getTranslateX();
    public native int getTranslateY();
    public native void setClip(int x, int y, int width, int height);
    public native int getClipX();
    public native int getClipY();
    public native int getClipWidth();
    public native int getClipHeight();
}
