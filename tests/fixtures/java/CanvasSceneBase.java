// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import org.j2mevm.probe.SessionClock;

public class CanvasSceneBase extends Canvas {
    private Display display;
    private int log;
    private int width;
    private int height;
    private int initialWidth;
    private int initialHeight;
    private int paintCount;
    private int keyValue;
    private int shownDuringPaint;
    private int marker;
    private Graphics retained;
    private Graphics firstGraphics;

    public CanvasSceneBase(Display display) {
        super();
        this.display = display;
        initialWidth = getWidth();
        initialHeight = getHeight();
    }

    protected void sizeChanged(int width, int height) {
        log = log * 10 + 1;
        this.width = width;
        this.height = height;
    }

    protected void showNotify() {
        log = log * 10 + 2;
    }

    protected void paint(Graphics g) {
        log = log * 10 + 3;
        paintCount++;
        retained = g;
        if (paintCount == 1) {
            firstGraphics = g;
        }
        shownDuringPaint = isShown() ? 1 : 0;
        g.setColor(0x123456);
        g.fillRect(0, 0, getWidth(), getHeight());
        SessionClock.delayNanos(10);
        g.setColor(0x345678);
        g.fillRect(0, 0, 1, 1);
        marker = 42;
        g.translate(1, 0);
    }

    protected void keyPressed(int code) {
        log = log * 10 + 4;
        keyValue = code;
        if (code == 49) {
            repaint(0, 0, 1, 1);
        }
        if (code == 50) {
            display.setCurrent(null);
        }
        if (code == 51) {
            firstGraphics.fillRect(0, 0, 1, 1);
        }
    }

    protected void keyReleased(int code) {
        log = log * 10 + 5;
        keyValue = code;
    }

    protected void hideNotify() {
        log = log * 10 + 6;
    }
}
