// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declaration; excluded from fixture archives.
package javax.microedition.lcdui;
public class Graphics {
    private Graphics() {}
    public native void fillRect(int x, int y, int width, int height);
    public native void setColor(int rgb);
}
