// SPDX-License-Identifier: GPL-3.0-only
package java.util;

public abstract class TimerTask implements Runnable {
    private Timer owner;
    private boolean unavailable;
    private long lastExecution;

    // The owning Timer guards the intrusive deadline queue and its ordering.
    TimerTask next;
    long deadline;
    long period;
    boolean fixedRate;

    protected TimerTask() {}

    public abstract void run();

    public boolean cancel() {
        Timer timer;
        synchronized (this) {
            timer = owner;
            owner = null;
            unavailable = true;
        }
        // Never acquire the Timer monitor while holding the task monitor.
        if (timer == null) return false;
        timer.remove(this);
        return true;
    }

    public synchronized long scheduledExecutionTime() { return lastExecution; }

    final synchronized void attach(Timer timer) {
        if (unavailable) throw new IllegalStateException();
        unavailable = true;
        owner = timer;
    }

    final synchronized boolean begin(long scheduled) {
        if (owner == null) return false;
        lastExecution = scheduled;
        if (period == 0) owner = null;
        return true;
    }

    final synchronized void discard() { owner = null; }
}
