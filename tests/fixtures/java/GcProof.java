// SPDX-License-Identifier: GPL-3.0-only
public final class GcProof {
    public static GcNode retainedHead;
    public static int retainedCount;
    public static int[] latestArray;

    public static int makeGarbage() {
        for (int i = 0; i < 512; i++) {
            new GcNode(null, i);
        }
        return 42;
    }

    public static int retainAll() {
        for (int i = 0; i < 65; i++) {
            retainedHead = new GcNode(retainedHead, i);
            retainedCount++;
        }
        return retainedCount;
    }

    public static int arrayGarbage() {
        for (int i = 0; i < 4; i++) {
            latestArray = new int[524288];
            latestArray[0] = i;
        }
        return latestArray[0];
    }
}
