// SPDX-License-Identifier: GPL-3.0-only
public final class RunnableProof {
    private static int result;

    public static int dispatch() {
        result = 10;
        Runnable target = new RunnableAction();
        target.run();
        return result;
    }

    public static void markFirst() {
        result += 20;
    }

    public static void markSecond() {
        result += 12;
    }
}

final class RunnableAction implements Runnable {
    public RunnableAction() { }

    public void run() {
        RunnableProof.markFirst();
        RunnableProof.markSecond();
    }
}
