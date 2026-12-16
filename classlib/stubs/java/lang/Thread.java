// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

public class Thread implements Runnable {
    public static final int MIN_PRIORITY = 1;
    public static final int NORM_PRIORITY = 5;
    public static final int MAX_PRIORITY = 10;

    public Thread() {}
    public Thread(Runnable target) {}
    public Thread(String name) {}
    public Thread(Runnable target, String name) {}
    public void start() {}
    public void run() {}
    public final void setPriority(int newPriority) {}
    public final int getPriority() { return NORM_PRIORITY; }
    public final String getName() { return null; }
    public String toString() { return ""; }
    public static Thread currentThread() { return null; }
    public static void sleep(long millis) throws InterruptedException {}
}
