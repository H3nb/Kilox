// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only declarations; never packaged in the application JAR.
package javax.microedition.lcdui;
public class Image {
    private Image() {}
    public static native Image createImage(byte[] data, int offset, int length);
    public static native Image createImage(java.io.InputStream stream) throws java.io.IOException;
    public static native Image createImage(int width, int height);
    public native int getWidth();
    public native int getHeight();
    public native boolean isMutable();
    public native Graphics getGraphics();
    public native void getRGB(int[] data, int offset, int scanlength, int x, int y, int width, int height);
}
