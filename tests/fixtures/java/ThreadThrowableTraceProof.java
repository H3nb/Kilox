// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;

public final class ThreadThrowableTraceProof {
    public static Thread worker;
    public static IOException retained;
    public static int completed;

    public static int launch() {
        worker = new Thread(new ThreadThrowableTask());
        worker.start();
        return 42;
    }

    public static int observer() {
        return 7;
    }
}

final class ThreadThrowableTask implements Runnable {
    public void run() {
        try {
            throw new IOException("threaded");
        } catch (IOException failure) {
            ThreadThrowableTraceProof.retained = failure;
            ThreadThrowableTraceProof.completed = 1;
        }
    }
}
