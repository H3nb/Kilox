// SPDX-License-Identifier: GPL-3.0-only
public final class CurrentThreadProof {
    static Thread rootThread;
    static Thread workerThread;
    static Thread gateThread;
    static int gateEntered;
    static int workerIdentity;
    static int workerPriority;
    static int workerBeforeGate;

    public static int main() {
        Thread first = Thread.currentThread();
        Thread repeated = Thread.currentThread();
        if (first == null || first != repeated || !first.isAlive()) {
            return -1;
        }
        first.setPriority(Thread.MAX_PRIORITY);
        if (first.getPriority() != Thread.MAX_PRIORITY) {
            return -2;
        }
        first = null;
        repeated = null;
        System.gc();
        Thread second = Thread.currentThread();
        if (second.getPriority() != Thread.MAX_PRIORITY || !second.isAlive()) {
            return -10;
        }
        rootThread = second;
        int spins = 0;
        while (spins < 100) {
            spins++;
        }
        if (gateEntered != 0) {
            return -3;
        }

        workerThread = new CurrentThreadWorker();
        if (workerThread.getPriority() != second.getPriority()) {
            return -4;
        }
        workerThread.start();
        try {
            Thread.sleep(1000L);
        } catch (InterruptedException unexpected) {
            return -5;
        }
        if (Thread.currentThread() != rootThread) {
            return -6;
        }
        while (workerThread.isAlive()) {
            Thread.yield();
        }
        if (workerIdentity != 1
                || workerPriority != Thread.MAX_PRIORITY
                || workerBeforeGate != 1) {
            return -7;
        }
        return 42;
    }

    public static int gate() {
        gateEntered = 1;
        Thread current = Thread.currentThread();
        gateThread = current;
        try {
            Thread.sleep(2000L);
        } catch (InterruptedException unexpected) {
            return -8;
        }
        if (Thread.currentThread() != gateThread
                || rootThread.isAlive()
                || workerThread.isAlive()) {
            return -9;
        }
        return 43;
    }
}

final class CurrentThreadWorker extends Thread {
    public void run() {
        Thread first = Thread.currentThread();
        Thread second = Thread.currentThread();
        CurrentThreadProof.workerIdentity = first == this && second == this ? 1 : 0;
        CurrentThreadProof.workerPriority = getPriority();
        CurrentThreadProof.workerBeforeGate = CurrentThreadProof.gateEntered == 0 ? 1 : 0;
        try {
            Thread.sleep(1000L);
        } catch (InterruptedException unexpected) {
            CurrentThreadProof.workerIdentity = 0;
        }
        if (Thread.currentThread() != this) {
            CurrentThreadProof.workerIdentity = 0;
        }
    }
}
