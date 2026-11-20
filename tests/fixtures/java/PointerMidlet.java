// SPDX-License-Identifier: GPL-3.0-only

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class PointerMidlet extends MIDlet {
    public PointerMidlet() {}

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new PointerCanvas());
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class PointerCanvas extends Canvas {
    static int capabilities;
    static int order;
    static int pressX, pressY, dragX, dragY, releaseX, releaseY, key;

    PointerCanvas() {
        capabilities = (hasPointerEvents() ? 1 : 0) + (hasPointerMotionEvents() ? 2 : 0);
    }

    protected void pointerPressed(int x, int y) {
        super.pointerPressed(x, y);
        pressX = x;
        pressY = y;
        order = order * 10 + 1;
        try {
            Thread.sleep(10);
        } catch (InterruptedException fault) {
            order = -1;
        }
        order = order * 10 + 2;
    }

    protected void keyPressed(int code) {
        key = code;
        order = order * 10 + 3;
    }

    protected void pointerDragged(int x, int y) {
        dragX = x;
        dragY = y;
        order = order * 10 + 4;
    }

    protected void pointerReleased(int x, int y) {
        releaseX = x;
        releaseY = y;
        order = order * 10 + 5;
    }

    protected void paint(Graphics graphics) {}
}
