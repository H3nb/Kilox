// SPDX-License-Identifier: GPL-3.0-only
public final class CheckpointState {
    public CheckpointState() { }

    public static int evaluate() {
        int iteration = 0;
        int stale;
        while (iteration < 2) {
            if (iteration == 0) {
                stale = 99;
                if (stale != 99) return 1;
            }
            iteration++;
        }
        return 5 + helper(2);
    }

    public static int altEntry() { return 2; }

    private static int helper(int value) {
        value = 3;
        return value + 5;
    }
}
