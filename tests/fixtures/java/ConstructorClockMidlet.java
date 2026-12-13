// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ConstructorClockMidlet extends MIDlet implements Runnable {
    public static long initial;
    public static long elapsed;
    private volatile boolean ready;

    static {
        initial = System.currentTimeMillis();
        while (System.currentTimeMillis() == initial) {}
    }

    public ConstructorClockMidlet() {
        new Thread(this).start();
        while (!ready) {}
        elapsed = System.currentTimeMillis() - initial;
    }

    public void run() {
        try {
            Thread.sleep(20);
            ready = true;
        } catch (InterruptedException ignored) {}
    }

    protected void startApp() {}
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
