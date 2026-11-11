// SPDX-License-Identifier: GPL-3.0-only
public final class ArrayCopyReceiver implements ArrayCopyDispatch {
    public int mix(int[] values, int a, int b, long wide, int c, int d, int e, int f) {
        values[0] = a + b + (int) wide + c + d + e + f;
        return values[0];
    }
}
