// SPDX-License-Identifier: GPL-3.0-only
// Compile-only API declarations. The fixture ships only application classes.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void setColor(int rgb);
    public native void translate(int x, int y);
    public native void setClip(int x, int y, int width, int height);
    public native void fillArc(int x, int y, int width, int height, int startAngle, int arcAngle);
    public native void drawArc(int x, int y, int width, int height, int startAngle, int arcAngle);
}
