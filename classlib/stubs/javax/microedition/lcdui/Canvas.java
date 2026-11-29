// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {}
    public void setFullScreenMode(boolean mode) {}
    protected abstract void paint(Graphics g);
}
