// SPDX-License-Identifier: GPL-3.0-only
import java.util.Date;

/** Original guest proof exercising classlib java.lang.Runtime and java.util.Date. */
public class ClasslibCoreProof {
    public static int verifyRuntimeAndDate() {
        Runtime r1 = Runtime.getRuntime();
        Runtime r2 = Runtime.getRuntime();
        if (r1 == null || r1 != r2) {
            return 1;
        }
        long total = r1.totalMemory();
        long free = r1.freeMemory();
        if (total <= 0L || free <= 0L || free > total) {
            return 2;
        }
        r1.gc();

        boolean caughtExit = false;
        try {
            r1.exit(0);
        } catch (SecurityException e) {
            caughtExit = true;
        }
        if (!caughtExit) {
            return 3;
        }

        Date epoch = new Date(0L);
        if (epoch.getTime() != 0L) {
            return 4;
        }
        if (!"Thu Jan 01 00:00:00 UTC 1970".equals(epoch.toString())) {
            return 5;
        }

        Date copy = new Date(123456L);
        copy.setTime(0L);
        if (!epoch.equals(copy) || epoch.hashCode() != copy.hashCode()) {
            return 6;
        }

        Date later = new Date(1700000000000L);
        if (epoch.equals(later)) {
            return 7;
        }
        if (!"Tue Nov 14 22:13:20 UTC 2023".equals(later.toString())) {
            return 8;
        }

        return 42;
    }
}
