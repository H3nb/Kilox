// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declarations, excluded from the application.
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {}
    protected abstract void paint(Graphics graphics);
    protected void sizeChanged(int width, int height) {}
    public native void setFullScreenMode(boolean enabled);
}
