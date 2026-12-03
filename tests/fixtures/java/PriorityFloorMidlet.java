// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class PriorityFloorMidlet extends MIDlet {
    public static int highSpins;
    public static int lowTurns;
    public static int firstHigh;
    public static int lastHigh;
    private static boolean done;

    protected void startApp() {
        Thread high = new Thread(new Worker(true));
        Thread low = new Thread(new Worker(false));
        high.setPriority(Thread.MAX_PRIORITY);
        low.setPriority(Thread.MIN_PRIORITY);
        high.start();
        low.start();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    private static final class Worker implements Runnable {
        private final boolean high;

        Worker(boolean high) { this.high = high; }

        public void run() {
            if (high) {
                while (!done) {
                    highSpins++;
                }
            } else {
                for (int turn = 0; turn < 4; turn++) {
                    int observed = highSpins;
                    if (observed <= lastHigh) {
                        lowTurns = -1;
                        done = true;
                        return;
                    }
                    if (turn == 0) {
                        firstHigh = observed;
                    }
                    lastHigh = observed;
                    lowTurns++;
                    Thread.yield();
                }
                done = true;
            }
        }
    }
}
