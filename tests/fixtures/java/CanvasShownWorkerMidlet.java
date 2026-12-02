// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class CanvasShownWorkerMidlet extends MIDlet {
    static int sizeChangedCount;
    static int showNotifyCount;
    static int shownOnFirstRun;
    static int showNotifyBeforeRun;
    static int sizeChangedBeforeRun;
    static int paintCount;

    protected void startApp() {
        ShownCheckCanvas canvas = new ShownCheckCanvas();
        Display.getDisplay(this).setCurrent(canvas);
        new Thread(canvas).start();
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}

final class ShownCheckCanvas extends Canvas implements Runnable {
    protected void sizeChanged(int width, int height) {
        CanvasShownWorkerMidlet.sizeChangedCount++;
    }

    protected void showNotify() {
        CanvasShownWorkerMidlet.showNotifyCount++;
    }

    public void run() {
        CanvasShownWorkerMidlet.shownOnFirstRun = isShown() ? 1 : 0;
        CanvasShownWorkerMidlet.showNotifyBeforeRun = CanvasShownWorkerMidlet.showNotifyCount;
        CanvasShownWorkerMidlet.sizeChangedBeforeRun = CanvasShownWorkerMidlet.sizeChangedCount;
    }

    protected void paint(Graphics g) {
        g.setColor(0x00FF00);
        g.fillRect(0, 0, getWidth(), getHeight());
        CanvasShownWorkerMidlet.paintCount++;
    }
}
