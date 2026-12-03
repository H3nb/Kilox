// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {
    }

    protected abstract void paint(Graphics graphics);

    protected void sizeChanged(int width, int height) {
    }

    protected void showNotify() {
    }

    protected void hideNotify() {
    }

    protected void keyPressed(int code) {
    }

    protected void keyReleased(int code) {
    }

    public final native void repaint();
    public final native void repaint(int x, int y, int width, int height);
    public final native void serviceRepaints();
    public native void setFullScreenMode(boolean enabled);
}
