// SPDX-License-Identifier: MPL-2.0
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {}
    public void setFullScreenMode(boolean mode) {}
    public boolean hasRepeatEvents() { return false; }
    public boolean hasPointerEvents() { return false; }
    public String getKeyName(int keyCode) { return ""; }
    public final native void repaint();
    protected abstract void paint(Graphics g);
}
