// SPDX-License-Identifier: GPL-3.0-only
public final class MonitorProof {
    private static MonitorProof lock;
    private static int ready;
    private static int payload;
    private static NullPointerException saved;
    private static MonitorProof firstLock;
    private static MonitorProof secondLock;
    private static int firstReady;
    private static int secondReady;
    private static int firstHeld;
    private static int secondHeld;

    public MonitorProof() {
        super();
    }

    public static int owner() {
        MonitorProof held = new MonitorProof();
        lock = held;
        synchronized (held) {
            ready = 1;
            int count = 0;
            while (count < 60) count++;
            return nested(held);
        }
    }

    private static int nested(MonitorProof held) {
        synchronized (held) {
            payload = 41;
            int count = 0;
            while (count < 20) count++;
            return payload;
        }
    }

    public static int contender() {
        while (ready == 0) { }
        synchronized (lock) {
            return payload;
        }
    }

    private static int fail() {
        throw null;
    }

    public static int cleanupOwner() {
        MonitorProof held = new MonitorProof();
        lock = held;
        synchronized (held) {
            ready = 1;
            int count = 0;
            while (count < 60) count++;
            return fail();
        }
    }

    public static int nullEnter() {
        try {
            synchronized ((MonitorProof) null) {
                return 1;
            }
        } catch (NullPointerException caught) {
            saved = caught;
            return 31;
        }
    }

    public static int deadlockFirst() {
        firstLock = new MonitorProof();
        firstReady = 1;
        while (secondReady == 0) { }
        synchronized (firstLock) {
            firstHeld = 1;
            while (secondHeld == 0) { }
            synchronized (secondLock) { }
        }
        return 1;
    }

    public static int deadlockSecond() {
        secondLock = new MonitorProof();
        secondReady = 1;
        while (firstReady == 0) { }
        synchronized (secondLock) {
            secondHeld = 1;
            while (firstHeld == 0) { }
            synchronized (firstLock) { }
        }
        return 2;
    }

    public static int busy() {
        int count = 0;
        while (count < 200) count++;
        return 7;
    }
}
