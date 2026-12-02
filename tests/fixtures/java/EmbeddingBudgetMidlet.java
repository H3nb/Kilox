// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.midlet.MIDlet;

public final class EmbeddingBudgetMidlet extends MIDlet implements Runnable {
    static int constructed;
    static int startWork;
    static int startCalls;
    static int workerRuns;
    static int awake;
    static int painted;

    public EmbeddingBudgetMidlet() {
        constructed = work();
    }

    static int work() {
        int sum = 0;
        for (int i = 0; i < 12000; i++) sum += i;
        return sum;
    }

    protected void startApp() {
        startCalls++;
        startWork = work();
        new Thread(this).start();
        Thread.yield();
        try {
            Thread.sleep(10);
            Manager.playTone(69, 100, 80);
        } catch (InterruptedException error) {
            awake = -1;
            return;
        } catch (MediaException error) {
            awake = -2;
            return;
        }
        awake = 1;
        Display.getDisplay(this).setCurrent(new EmbeddingBudgetCanvas());
    }

    public void run() { workerRuns++; }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class EmbeddingBudgetCanvas extends Canvas {
    private int key;

    protected void keyPressed(int keyCode) {
        key = keyCode;
        repaint();
    }

    protected void paint(Graphics graphics) {
        graphics.setColor(key == 0 ? 0x112233 : key == '1' ? 0x445566 : 0x778899);
        graphics.fillRect(0, 0, getWidth(), getHeight());
        if (key != 0) EmbeddingBudgetMidlet.painted = EmbeddingBudgetMidlet.work();
    }
}
