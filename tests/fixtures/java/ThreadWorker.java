// SPDX-License-Identifier: GPL-3.0-only
public final class ThreadWorker extends Thread {
    public ThreadWorker() {
        super();
    }

    public void run() {
        ThreadProof.workerEntered = 1;
        try {
            Thread.sleep(3000L);
        } catch (Exception failure) {
            ThreadProof.workerFailure = 1;
        }
        ThreadProof.workerCompleted = 1;
    }
}