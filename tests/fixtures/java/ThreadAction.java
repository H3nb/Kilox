// SPDX-License-Identifier: GPL-3.0-only
public final class ThreadAction implements Runnable {
    public ThreadAction() { }

    public void run() {
        ThreadProof.actionEntered = 1;
        Thread.yield();
        ThreadProof.actionCompleted = 1;
    }
}