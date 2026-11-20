// SPDX-License-Identifier: GPL-3.0-only

public final class GuestGcProof {
    private static int[] discarded;
    private static int ready;

    public static int direct() {
        discarded = new int[1];
        int[] retained = new int[1];
        retained[0] = 42;
        discarded = null;
        System.gc();
        return retained[0];
    }

    public static int collect() {
        discarded = new int[1];
        while (ready == 0) {
            Thread.yield();
        }
        discarded = null;
        System.gc();
        return 42;
    }

    public static int retainAcrossSleep() {
        int[] retained = new int[1];
        retained[0] = 73;
        ready = 1;
        try {
            Thread.sleep(1);
        } catch (InterruptedException unexpected) {
            return -1;
        }
        return retained[0];
    }
}
