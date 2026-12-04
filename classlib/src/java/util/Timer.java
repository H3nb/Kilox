// SPDX-License-Identifier: GPL-3.0-only
package java.util;

public class Timer {
    private TimerTask first;
    private boolean workerActive;
    private boolean cancelled;

    public Timer() {}

    public void schedule(TimerTask task, long delay) {
        scheduleTask(task, delayedTime(delay), 0, false);
    }

    public void schedule(TimerTask task, Date time) {
        scheduleTask(task, time.getTime(), 0, false);
    }

    public void schedule(TimerTask task, long delay, long period) {
        scheduleTask(task, delayedTime(delay), positivePeriod(period), false);
    }

    public void schedule(TimerTask task, Date time, long period) {
        scheduleTask(task, time.getTime(), positivePeriod(period), false);
    }

    public void scheduleAtFixedRate(TimerTask task, long delay, long period) {
        scheduleTask(task, delayedTime(delay), positivePeriod(period), true);
    }

    public void scheduleAtFixedRate(TimerTask task, Date time, long period) {
        scheduleTask(task, time.getTime(), positivePeriod(period), true);
    }

    private static long delayedTime(long delay) {
        long due = System.currentTimeMillis() + delay;
        if (delay < 0 || due < 0) throw new IllegalArgumentException();
        return due;
    }

    private static long positivePeriod(long period) {
        if (period <= 0) throw new IllegalArgumentException();
        return period;
    }

    private synchronized void scheduleTask(TimerTask task, long due, long period, boolean fixedRate) {
        if (task == null) throw new NullPointerException();
        if (due < 0) throw new IllegalArgumentException();
        if (cancelled) throw new IllegalStateException();
        // Allocate before claiming the task and start only after the claim.
        // The worker cannot enter the queue while this method holds its monitor.
        Thread worker = workerActive ? null : new Thread(new TimerWorker(this));
        task.attach(this);
        if (worker != null) {
            worker.start();
            workerActive = true;
        }
        task.deadline = due;
        task.period = period;
        task.fixedRate = fixedRate;
        if (insert(task)) notifyAll();
    }

    // Returns whether insertion changed the earliest deadline.
    private boolean insert(TimerTask task) {
        if (first == null || task.deadline < first.deadline) {
            task.next = first;
            first = task;
            return true;
        }
        TimerTask previous = first;
        while (previous.next != null && previous.next.deadline <= task.deadline) {
            previous = previous.next;
        }
        task.next = previous.next;
        previous.next = task;
        return false;
    }

    final synchronized void remove(TimerTask task) {
        if (first == task) {
            removeFirst();
            notifyAll();
            return;
        }
        for (TimerTask previous = first; previous != null; previous = previous.next) {
            if (previous.next == task) {
                previous.next = task.next;
                task.next = null;
                return;
            }
        }
    }

    private TimerTask removeFirst() {
        TimerTask task = first;
        first = task.next;
        task.next = null;
        return task;
    }

    public void cancel() { close(); }

    private synchronized void close() {
        cancelled = true;
        while (first != null) removeFirst().discard();
        notifyAll();
    }

    private synchronized TimerTask nextTask() {
        while (first != null) {
            TimerTask task = first;
            long now = System.currentTimeMillis();
            long due = task.deadline;
            if (due > now) {
                long delay = due - now;
                try {
                    wait(delay > 0 ? delay : 9223372036854775807L);
                } catch (InterruptedException interrupted) {
                    // Wakeups only signal that the queue should be examined again.
                }
                continue;
            }
            removeFirst();
            long scheduled = task.fixedRate || task.period == 0 ? due : now;
            if (!task.begin(scheduled)) continue;
            if (task.period != 0) {
                long next = scheduled + task.period;
                if (next >= scheduled) {
                    task.deadline = next;
                    insert(task);
                } else {
                    task.discard();
                }
            }
            return task;
        }
        // A future schedule may start a new worker. No idle context is needed.
        workerActive = false;
        return null;
    }

    final void runTasks() {
        boolean finished = false;
        try {
            TimerTask task;
            while ((task = nextTask()) != null) task.run();
            finished = true;
        } finally {
            if (!finished) close();
        }
    }
}
