// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

final class GlesMatrix {
    private final float[] values;
    private int top;

    GlesMatrix(int capacity) {
        values = new float[capacity * 16];
        identity();
    }

    static void identity(float[] values, int offset) {
        for (int i = 0; i < 16; i++) values[offset + i] = i % 5 == 0 ? 1.0f : 0.0f;
    }

    void identity() { identity(values, top); }

    boolean push() {
        if (top == values.length - 16) return false;
        System.arraycopy(values, top, values, top + 16, 16);
        top += 16;
        return true;
    }

    boolean pop() {
        if (top == 0) return false;
        top -= 16;
        return true;
    }

    void load(float[] data, int offset) { System.arraycopy(data, offset, values, top, 16); }
    void copy(float[] data, int offset) { System.arraycopy(values, top, data, offset, 16); }

    void multiply(float[] right, int offset, float[] result) {
        for (int col = 0; col < 16; col += 4) {
            for (int row = 0; row < 4; row++) {
                int l = top + row;
                int r = offset + col;
                result[col + row] = values[l] * right[r] + values[l + 4] * right[r + 1]
                        + values[l + 8] * right[r + 2] + values[l + 12] * right[r + 3];
            }
        }
        load(result, 0);
    }

    void transform(float[] data, int offset, float[] dest, int destOffset) {
        for (int row = 0; row < 4; row++) {
            int l = top + row;
            dest[destOffset + row] = values[l] * data[offset] + values[l + 4] * data[offset + 1]
                    + values[l + 8] * data[offset + 2] + values[l + 12] * data[offset + 3];
        }
    }
}
