// SPDX-License-Identifier: GPL-3.0-only
public final class SwitchProof {
    public static int denseValue(int key) {
        switch (key) {
            case -2: return 11;
            case -1: return 13;
            case 0: return 17;
            case 1: return 19;
            case 2: return 23;
            default: return 29;
        }
    }

    private static int sparseValue(int key) {
        switch (key) {
            case Integer.MIN_VALUE: return 31;
            case -10000: return 37;
            case 17: return 41;
            case Integer.MAX_VALUE: return 43;
            default: return 47;
        }
    }

    private static int sharedFallthroughValue(int key) {
        int value = 0;
        switch (key) {
            case -1:
                value += 3;
            case 0:
                value += 5;
                break;
            case 5:
            case 8:
                value += 7;
                break;
            default:
                value += 11;
        }
        return value;
    }

    private static int nestedLoopValue(int count) {
        int total = 0;
        int outer = count;
        while (outer > 0) {
            int inner = outer;
            while (inner > 0) {
                switch (inner) {
                    case 1: total += 3; break;
                    case 2: total += 5; break;
                    default: total += 7;
                }
                inner--;
            }
            outer--;
        }
        return total;
    }

    public static int denseRoot() {
        if (denseValue(-3) != 29 || denseValue(3) != 29) return 1;
        if (denseValue(-2) != 11 || denseValue(-1) != 13) return 2;
        if (denseValue(0) != 17 || denseValue(1) != 19 || denseValue(2) != 23) return 3;
        return 0;
    }

    public static int sparseRoot() {
        if (sparseValue(Integer.MIN_VALUE) != 31) return 1;
        if (sparseValue(-10000) != 37 || sparseValue(17) != 41) return 2;
        if (sparseValue(Integer.MAX_VALUE) != 43 || sparseValue(18) != 47) return 3;
        return 0;
    }

    public static int sharedFallthroughRoot() {
        if (sharedFallthroughValue(-1) != 8 || sharedFallthroughValue(0) != 5) return 1;
        if (sharedFallthroughValue(5) != 7 || sharedFallthroughValue(8) != 7) return 2;
        if (sharedFallthroughValue(17) != 11) return 3;
        return 0;
    }

    public static int nestedLoopRoot() {
        return nestedLoopValue(2) == 11
                && nestedLoopValue(0) == 0
                && nestedLoopValue(-1) == 0 ? 0 : 1;
    }
}
