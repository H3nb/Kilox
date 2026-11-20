// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declaration; excluded from fixture archives.
package javax.microedition.lcdui;
public class Image {
    private Image() {}
    public static native Image createImage(int width, int height);
    public static native Image createRGBImage(int[] data, int width, int height, boolean alpha);
    public static native Image createImage(Image source, int x, int y, int width, int height, int transform);
    public native Graphics getGraphics();
    public native void getRGB(int[] data, int offset, int scanlength, int x, int y, int width, int height);
    public native int getWidth();
    public native int getHeight();
    public native boolean isMutable();
}
