// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations; excluded from application JARs.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void fillRect(int x, int y, int width, int height);
    public native void setColor(int rgb);
    public native void translate(int x, int y);
    public native void setClip(int x, int y, int width, int height);
}
