// SPDX-License-Identifier: GPL-3.0-only
public final class SynchronizedMethodProof {
    private static Gate shared;
    static int attempted;

    public static int owner() {
        Shared target = new Shared();
        SyncBase base = target;
        shared = target;
        if (base.selected() != 29) {
            return -1;
        }
        try {
            target.holdUntilAttempt();
            return -2;
        } catch (RuntimeException expected) {
            return 41;
        }
    }

    public static int contender() {
        while (shared == null) {}
        Gate target = shared;
        attempted = 1;
        return target.enter();
    }
}

interface Gate {
    int enter();
}

class SyncBase {
    public int selected() {
        return 11;
    }
}

final class Shared extends SyncBase implements Gate {
    public synchronized int selected() {
        return 29;
    }

    public synchronized int holdUntilAttempt() {
        if (privateValue() != 1) {
            return -3;
        }
        try {
            privateFailure();
            return -4;
        } catch (RuntimeException expected) {
        }
        while (SynchronizedMethodProof.attempted == 0) {}
        throw new RuntimeException();
    }

    private synchronized int privateValue() {
        synchronized (this) {
            return 1;
        }
    }

    private synchronized void privateFailure() {
        throw new RuntimeException();
    }

    public synchronized int enter() {
        return 17;
    }
}
