// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class ForegroundPriorityMidlet extends MIDlet {
    static int initialized;
    static int paintedDuringInitialization;
    static int painted;
    static int framesWhileWorkerRuns;

    protected void startApp() {
        PriorityCanvas canvas = new PriorityCanvas();
        Display.getDisplay(this).setCurrent(canvas);
        Thread worker = new Thread(canvas);
        worker.setPriority(Thread.MAX_PRIORITY);
        worker.start();
        for (int i = 1; i <= 64; i++) {
            initialized = i;
        }
        try {
            Thread.sleep(5L);
        } catch (InterruptedException unexpected) {
            return;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class PriorityCanvas extends Canvas implements Runnable {
    private volatile boolean waitingForPaint;

    public void run() {
        waitingForPaint = true;
        repaint();
        while (waitingForPaint) {}
    }

    protected void paint(Graphics g) {
        ForegroundPriorityMidlet.painted = 1;
        if (ForegroundPriorityMidlet.initialized != 64) {
            ForegroundPriorityMidlet.paintedDuringInitialization++;
        }
        if (waitingForPaint) {
            ForegroundPriorityMidlet.framesWhileWorkerRuns++;
            waitingForPaint = false;
        }
    }
}
