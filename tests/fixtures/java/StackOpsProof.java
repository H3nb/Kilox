// SPDX-License-Identifier: GPL-3.0-only
public final class StackOpsProof {
    private int narrow;
    private long wide;
    private Object alias;

    public static int answer() {
        StackOpsProof holder = new StackOpsProof();
        int[] ints = new int[1];
        long[] longs = new long[1];
        int result = (holder.narrow = 7) + (int) (holder.wide = 9L)
                + (ints[0] = 11) + (int) (longs[0] = 15L);
        if ((holder.alias = holder) != holder || holder.alias != holder
                || holder.narrow != 7 || holder.wide != 9L
                || ints[0] != 11 || longs[0] != 15L) {
            return -1;
        }
        return result;
    }
}
