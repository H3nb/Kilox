// SPDX-License-Identifier: GPL-3.0-only

public final class WallClockProof {
    private static long before, after;

    public static int waitAndRead() {
        before = System.currentTimeMillis();
        try {
            Thread.sleep(1);
        } catch (InterruptedException unexpected) {
            return -1;
        }
        after = System.currentTimeMillis();
        return 42;
    }

    public static int observer() {
        return 17;
    }
}
