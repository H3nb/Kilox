// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declarations, excluded from the application.
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {}
    protected abstract void paint(Graphics graphics);
    protected void pointerPressed(int x, int y) {}
    protected void pointerDragged(int x, int y) {}
    protected void pointerReleased(int x, int y) {}
    public native boolean hasPointerEvents();
    public native boolean hasPointerMotionEvents();
}
