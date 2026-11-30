// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;
import org.j2mevm.probe.SessionClock;

public class CanvasServiceRace extends MIDlet {
    static int paintsStarted;
    static int paintsCompleted;
    static int paintsCompletedAtServiceReturn;

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new ServiceRaceCanvas());
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}

class ServiceRaceCanvas extends Canvas implements Runnable {
    protected void keyPressed(int code) {
        new Thread(this).start();
    }

    public void run() {
        repaint();
        SessionClock.delayNanos(1);
        serviceRepaints();
        CanvasServiceRace.paintsCompletedAtServiceReturn = CanvasServiceRace.paintsCompleted;
    }

    protected void paint(Graphics graphics) {
        CanvasServiceRace.paintsStarted++;
        graphics.setColor(0x123456);
        graphics.fillRect(0, 0, getWidth(), getHeight());
        SessionClock.delayNanos(10);
        graphics.setColor(0x345678);
        graphics.fillRect(0, 0, getWidth(), getHeight());
        CanvasServiceRace.paintsCompleted++;
    }
}
