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
    private int serviceInPaint;
    private int serviceReturnPaintCount;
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

    protected synchronized void paint(Graphics g) {
        log = log * 10 + 3;
        paintCount++;
        retained = g;
        if (serviceInPaint == 1) {
            serviceInPaint = 2;
            repaint(1, 0, 1, 1);
            serviceRepaints();
        } else if (serviceInPaint == 2) {
            serviceInPaint = 3;
            repaint(2, 0, 1, 1);
        }
        if (paintCount == 1) {
            firstGraphics = g;
        }
        shownDuringPaint = isShown() ? 1 : 0;
        g.setColor(0x123456);
        g.fillRect(0, 0, getWidth(), getHeight());
        SessionClock.delayNanos(10);
        g.setColor(0x345678);
        if (serviceInPaint > 0) {
            g.fillRect(0, 0, getWidth(), getHeight());
        } else {
            g.fillRect(0, 0, 1, 1);
        }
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
        if (code == 52) {
            repaint(0, 0, 1, 1);
            serviceRepaints();
            serviceReturnPaintCount = paintCount;
        }
        if (code == 53) {
            serviceInPaint = 1;
            repaint(0, 0, 1, 1);
            serviceRepaints();
            serviceReturnPaintCount = paintCount;
        }
        if (code == 54) {
            serviceRepaints();
            serviceReturnPaintCount = paintCount;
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
