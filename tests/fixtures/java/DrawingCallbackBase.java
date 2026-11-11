// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import org.j2mevm.probe.SessionClock;

public class DrawingCallbackBase {
    private Image image;
    private Graphics graphics;
    private Graphics received;
    private int width;
    private int height;
    private int paintCount;
    private int resizeCount;
    private int marker;

    public DrawingCallbackBase() {
        image = Image.createImage(3, 2);
        graphics = image.getGraphics();
    }

    protected void sizeChanged(int width, int height) {
        this.width = width;
        this.height = height;
        resizeCount++;
        SessionClock.delayNanos(10);
        marker = width + height;
    }

    protected void paint(Graphics g) {
        received = g;
        paintCount++;
        g.setColor(0x123456);
        g.translate(1, 0);
        g.setClip(0, 0, 2, 2);
        SessionClock.delayNanos(10);
        g.fillRect(0, 0, 2, 2);
        marker = 42;
    }

    public void paint(int value) {
        marker = -7;
    }

    public void rejectObject(Object value) {
        marker = -99;
    }
}
