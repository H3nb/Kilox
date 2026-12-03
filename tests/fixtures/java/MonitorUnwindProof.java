// SPDX-License-Identifier: GPL-3.0-only
public final class MonitorUnwindProof {
    private static final MonitorUnwindProof WAIT = new MonitorUnwindProof();
    private static final Object UNOWNED = new Object();
    public static Object mirror;
    public static int phase;
    public static int attempted;
    public static int caught;
    public static int sleeping;
    public static int resumed;
    private static int permits;

    public static int holder() {
        mirror = MonitorUnwindProof.class;
        hold();
        return -1;
    }

    private static synchronized void hold() {
        synchronized (MonitorUnwindProof.class) {
            phase = 1;
            while (attempted == 0) {}
            try {
                failNested(1);
            } catch (IllegalMonitorStateException expected) {
                caught = 1;
            }
        }
        // Scheduler-owned operation throws with only the method claim left.
        UNOWNED.notify();
    }

    private static synchronized void failNested(int depth) {
        if (depth == 0) {
            UNOWNED.notify();
        } else {
            failNested(depth - 1);
        }
    }

    public static int contender() {
        while (phase == 0) {}
        attempted = 1;
        return enter();
    }

    private static synchronized int enter() {
        return caught == 1 ? 42 : -2;
    }

    public static int waitOne() throws InterruptedException {
        return WAIT.await(43);
    }

    public static int waitTwo() throws InterruptedException {
        return WAIT.await(44);
    }

    private synchronized int await(int result) throws InterruptedException {
        synchronized (this) {
            sleeping++;
            while (permits == 0) {
                wait();
            }
            resumed++;
            return result;
        }
    }

    public static int notifier() {
        while (sleeping != 2) {}
        synchronized (WAIT) {
            permits = 1;
            WAIT.notify();
        }
        while (resumed == 0) {}
        if (resumed != 1) {
            return -3;
        }
        synchronized (WAIT) {
            WAIT.notifyAll();
        }
        while (resumed != 2) {}
        return 45;
    }
}
