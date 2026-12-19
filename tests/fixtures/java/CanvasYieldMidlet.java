// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class CanvasYieldMidlet extends MIDlet {
    static int shown;
    static int resumed;

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new YieldCanvas());
        while (shown == 0) Thread.yield();
        resumed = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class YieldCanvas extends Canvas {
    protected void showNotify() { CanvasYieldMidlet.shown++; }

    protected void paint(Graphics g) {
        g.setColor(0x123456);
        g.fillRect(0, 0, getWidth(), getHeight());
    }
}
