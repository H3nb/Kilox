// SPDX-License-Identifier: GPL-3.0-only
// Original WP05 multi-entry scheduler and checkpoint fixture.
public final class SchedulerProof {
    private static volatile int published;
    private static volatile int result;
    private static volatile SchedulerProof shared;

    private int payload;

    public SchedulerProof() {
    }

    public static int reader() {
        while (published == 0) { }
        return result;
    }

    public static int thrower() throws Throwable {
        throw new Throwable();
    }

    public static int publisher() {
        result = 41;
        published = 1;
        int count = 0;
        while (count < 40) {
            count++;
        }
        return 0;
    }

    public static int objectReader() {
        while (shared == null) { }
        return shared.payload;
    }

    public static int objectPublisher() {
        SchedulerProof value = new SchedulerProof();
        value.payload = 73;
        shared = value;
        int count = 0;
        while (count < 40) {
            count++;
        }
        return 0;
    }

    public static int busy() {
        int count = 0;
        while (count < 200) {
            count++;
        }
        return 0;
    }

    public static int allocateUntilLimit() {
        int count = 0;
        while (count < 65) {
            Object value = new Object();
            if (isNull(value) != 0) return -1;
            count++;
        }
        return count;
    }

    public static int frameLimit() {
        return descend(80);
    }

    public static int helperResult() {
        return 5 + descend(3);
    }

    private static int descend(int remaining) {
        return remaining == 0 ? 0 : descend(remaining - 1);
    }

    private static int isNull(Object value) {
        return value == null ? 1 : 0;
    }
}
