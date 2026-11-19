// SPDX-License-Identifier: GPL-3.0-only
public final class ThreadProof {
    public static ThreadWorker worker;
    public static Thread actionThread;
    public static int workerEntered;
    public static int workerCompleted;
    public static int actionEntered;
    public static int actionCompleted;
    public static int workerFailure;

    public static int start() {
        workerEntered = 0;
        workerCompleted = 0;
        actionEntered = 0;
        actionCompleted = 0;
        workerFailure = 0;

        worker = new ThreadWorker();
        worker.start();

        ThreadAction target = new ThreadAction();
        actionThread = new Thread(target);
        actionThread.start();
        return 42;
    }

    public static int observe() {
        int result = 0;
        if (workerEntered != 0) {
            result += 1;
        }
        if (workerCompleted != 0) {
            result += 2;
        }
        if (actionEntered != 0) {
            result += 4;
        }
        if (actionCompleted != 0) {
            result += 8;
        }
        if (workerFailure != 0) {
            result += 16;
        }
        if (worker != null && worker.isAlive()) {
            result += 32;
        }
        if (actionThread != null && actionThread.isAlive()) {
            result += 64;
        }
        return result;
    }

    public static int restart() {
        if (worker == null || worker.isAlive() || workerCompleted == 0) {
            return -1;
        }
        try {
            worker.start();
        } catch (IllegalThreadStateException alreadyStarted) {
            return 42;
        }
        return -2;
    }
}