// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API signatures; excluded from application archives.
package javax.microedition.lcdui.game;
import javax.microedition.lcdui.Graphics;
public abstract class Layer {
    Layer() {}
    public abstract void paint(Graphics graphics);
    public final int getX() { return 0; }
    public final int getY() { return 0; }
    public final int getWidth() { return 0; }
    public final int getHeight() { return 0; }
    public final boolean isVisible() { return true; }
    public void setPosition(int x, int y) {}
    public void move(int dx, int dy) {}
    public void setVisible(boolean visible) {}
}
