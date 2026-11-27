// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations, excluded from fixture JARs.
package javax.microedition.lcdui;
public class Graphics {
    public static final int SOLID = 0;
    public static final int DOTTED = 1;
    private Graphics() {}
    public native void fillRect(int x, int y, int width, int height);
    public native void drawLine(int x1, int y1, int x2, int y2);
    public native void drawRoundRect(int x, int y, int width, int height, int arcWidth, int arcHeight);
    public native void setStrokeStyle(int style);
    public native int getStrokeStyle();
    public native void setColor(int rgb);
    public native void setColor(int red, int green, int blue);
    public native void setGrayScale(int value);
    public native int getColor();
    public native int getRedComponent();
    public native int getGreenComponent();
    public native int getBlueComponent();
    public native void translate(int x, int y);
    public native int getTranslateX();
    public native int getTranslateY();
    public native void setClip(int x, int y, int width, int height);
    public native void clipRect(int x, int y, int width, int height);
    public native int getClipX();
    public native int getClipY();
    public native int getClipWidth();
    public native int getClipHeight();
    public native int getGrayScale();
}
