// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class WallClockMidlet extends MIDlet {
    private final long bootMillis = System.currentTimeMillis();
    private final String locale = System.getProperty("microedition.locale");

    protected void startApp() {
        WallClockCanvas canvas = new WallClockCanvas(bootMillis, locale);
        canvas.setFullScreenMode(true);
        Display.getDisplay(this).setCurrent(canvas);
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class WallClockCanvas extends Canvas {
    private final long bootMillis;
    private final String locale;

    WallClockCanvas(long bootMillis, String locale) {
        this.bootMillis = bootMillis;
        this.locale = locale;
    }

    protected void paint(Graphics graphics) {
        pixel(graphics, 0, (int) bootMillis);
        pixel(graphics, 1, (int) System.currentTimeMillis());
        pixel(graphics, 2, locale == null ? 0xffffff : locale.length());
        if (locale != null) {
            for (int i = 0; i < locale.length(); i++) {
                pixel(graphics, i + 3, locale.charAt(i));
            }
        }
    }

    protected void keyPressed(int key) {
        repaint();
    }

    private static void pixel(Graphics graphics, int x, int value) {
        graphics.setColor(value & 0xffffff);
        graphics.fillRect(x, 0, 1, 1);
    }
}
