// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class PriorityStarvationMidlet extends MIDlet {
    public static volatile boolean done;
    public static int highSpins;
    public static int normProgress;

    protected void startApp() {
        Thread high = new Thread(new Runnable() {
            public void run() {
                while (!done) {
                    highSpins++;
                }
            }
        });
        Thread normal = new Thread(new Runnable() {
            public void run() {
                normProgress = 42;
                done = true;
            }
        });
        high.setPriority(Thread.MAX_PRIORITY);
        normal.setPriority(Thread.NORM_PRIORITY);
        high.start();
        normal.start();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
