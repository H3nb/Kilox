// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.media.Manager;
import javax.microedition.midlet.MIDlet;

public final class SdkConformance extends MIDlet {
    private int checksum;

    public SdkConformance() {
        // Exceed even the fixed C ABI boot budget without sleeping or blocking.
        for (int i = 0; i < 400000; i++) checksum ^= i;
    }

    protected void startApp() {
        if (checksum != 0) throw new RuntimeException();
        Display.getDisplay(this).setCurrent(new OrderCanvas());
        try {
            Manager.playTone(69, 600, 60);
        } catch (Exception failure) {
            throw new RuntimeException();
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class OrderCanvas extends Canvas {
    private int history;

    OrderCanvas() {
        setFullScreenMode(true);
    }

    private void append(int marker) {
        history = ((history << 4) | marker) & 0xffff;
        repaint();
    }

    protected void keyPressed(int code) { append(code == 49 ? 1 : 3); }
    protected void keyReleased(int code) { append(code == 49 ? 2 : 4); }
    protected void pointerPressed(int x, int y) { append(x == 3 && y == 5 ? 5 : 7); }
    protected void pointerReleased(int x, int y) { append(x == 9 && y == 7 ? 6 : 8); }

    protected void paint(Graphics g) {
        g.setColor(0xa10000 | history);
        g.fillRect(0, 0, getWidth(), getHeight());
    }
}
