// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ThreadPriorityMidlet extends MIDlet {
    static int order;
    static int observed;
    static int inherited;

    protected void startApp() {
        PriorityWorker first = new PriorityWorker(1);
        PriorityWorker higher = new PriorityWorker(2);
        PriorityWorker tied = new PriorityWorker(3);
        if (first.getPriority() != Thread.NORM_PRIORITY) return;
        try {
            first.setPriority(Thread.MIN_PRIORITY - 1);
            return;
        } catch (IllegalArgumentException expected) {}
        try {
            first.setPriority(Thread.MAX_PRIORITY + 1);
            return;
        } catch (IllegalArgumentException expected) {}
        if (first.getPriority() != Thread.NORM_PRIORITY) return;

        first.start();
        higher.start();
        tied.start();
        try {
            Thread.sleep(5L);
        } catch (InterruptedException unexpected) {
            return;
        }

        first.setPriority(Thread.MIN_PRIORITY);
        higher.setPriority(Thread.MAX_PRIORITY);
        tied.setPriority(Thread.MAX_PRIORITY);
        observed = first.getPriority() * 100 + higher.getPriority() * 10 + tied.getPriority();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class PriorityWorker extends Thread {
    private final int tag;

    public PriorityWorker(int tag) {
        this.tag = tag;
    }

    public void run() {
        try {
            Thread.sleep(10L);
        } catch (InterruptedException unexpected) {
            return;
        }
        ThreadPriorityMidlet.order = ThreadPriorityMidlet.order * 10 + tag;
        if (tag == 2) {
            Thread.yield();
            ThreadPriorityMidlet.order = ThreadPriorityMidlet.order * 10 + 4;
            Thread.yield();
            ThreadPriorityMidlet.order = ThreadPriorityMidlet.order * 10 + 5;
            ThreadPriorityMidlet.inherited = new Thread().getPriority();
        }
    }
}
