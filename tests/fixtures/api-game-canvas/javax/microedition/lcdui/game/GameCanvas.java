// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

public abstract class GameCanvas extends Canvas {
    protected GameCanvas(boolean suppressKeyEvents) {
    }

    protected native Graphics getGraphics();

    public native int getKeyStates();

    public native void flushGraphics();

    public native void flushGraphics(int x, int y, int width, int height);

    public void paint(Graphics graphics) {
    }
}
