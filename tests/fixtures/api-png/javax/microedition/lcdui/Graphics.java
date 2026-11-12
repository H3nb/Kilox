// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only declarations; never packaged in the application JAR.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void setColor(int color);
    public native void fillRect(int x, int y, int width, int height);
    public native void drawImage(Image image, int x, int y, int anchor);
}
