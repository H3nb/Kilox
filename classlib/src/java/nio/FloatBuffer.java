// SPDX-License-Identifier: GPL-3.0-only
package java.nio;

public class FloatBuffer extends Buffer implements Comparable {
    private FloatBuffer(Object storage, int offset, int capacity, int position, int limit, boolean direct) {
        super(storage, offset, capacity, position, limit, direct);
    }

    FloatBuffer(byte[] bytes, int offset, int capacity, boolean direct) {
        this(bytes, offset, capacity, 0, capacity, direct);
    }

    public static FloatBuffer wrap(float[] array) { return wrap(array, 0, array.length); }

    public static FloatBuffer wrap(float[] array, int offset, int length) {
        checkRange(offset, length, array.length);
        return new FloatBuffer(array, 0, array.length, offset, offset + length, false);
    }

    public FloatBuffer slice() {
        int start = offset + position() * (hasArray() ? 1 : 4);
        return new FloatBuffer(storage, start, remaining(), 0, remaining(), direct);
    }

    public boolean isDirect() { return direct; }
    public final boolean hasArray() { return storage instanceof float[]; }

    public final float[] array() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return (float[]) storage;
    }

    public final int arrayOffset() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return offset;
    }

    private float read(int index) {
        if (hasArray()) return ((float[]) storage)[offset + index];
        return Float.intBitsToFloat(readBytes((byte[]) storage, offset + index * 4, 4));
    }

    private void write(int index, float value) {
        if (hasArray()) {
            ((float[]) storage)[offset + index] = value;
        } else {
            writeBytes((byte[]) storage, offset + index * 4, 4, Float.floatToIntBits(value));
        }
    }

    public float get() { return read(readIndex(1)); }
    public float get(int index) { return read(checkedIndex(index, 1)); }
    public FloatBuffer put(float value) {
        write(writeIndex(1), value);
        return this;
    }

    public FloatBuffer put(int index, float value) {
        write(checkedIndex(index, 1), value);
        return this;
    }

    public FloatBuffer get(float[] target, int start, int length) {
        checkRange(start, length, target.length);
        int position = readIndex(length);
        if (hasArray()) {
            System.arraycopy(storage, offset + position, target, start, length);
        } else {
            for (int i = 0; i < length; i++) target[start + i] = read(position + i);
        }
        return this;
    }

    public FloatBuffer put(float[] values, int start, int length) {
        checkRange(start, length, values.length);
        int position = writeIndex(length);
        if (hasArray()) {
            System.arraycopy(values, start, storage, offset + position, length);
        } else {
            for (int i = 0; i < length; i++) write(position + i, values[start + i]);
        }
        return this;
    }

    public FloatBuffer put(FloatBuffer source) {
        if (source == this) throw new IllegalArgumentException();
        int length = source.remaining();
        int position = writeIndex(length);
        int first = source.position();
        boolean array = hasArray();
        if (array == source.hasArray()) {
            int width = array ? 1 : 4;
            System.arraycopy(source.storage, source.offset + first * width,
                    storage, offset + position * width, length * width);
        } else {
            for (int i = 0; i < length; i++) write(position + i, source.read(first + i));
        }
        source.position(source.limit());
        return this;
    }

    public boolean equals(Object other) {
        return other instanceof FloatBuffer && compareTo(other) == 0;
    }

    public int compareTo(Object other) {
        FloatBuffer source = (FloatBuffer) other;
        int length = remaining() < source.remaining() ? remaining() : source.remaining();
        for (int i = 0; i < length; i++) {
            float left = read(position() + i);
            float right = source.read(source.position() + i);
            if (left != right) {
                if (Float.isNaN(left)) {
                    if (!Float.isNaN(right)) return 1;
                } else {
                    return Float.isNaN(right) || left < right ? -1 : 1;
                }
            }
        }
        return compareLength(source);
    }

    public int hashCode() {
        int hash = 1;
        for (int i = limit() - 1; i >= position(); i--) hash = 31 * hash + (int) get(i);
        return hash;
    }

    public FloatBuffer get(float[] target) { return get(target, 0, target.length); }

    public final FloatBuffer put(float[] values) { return put(values, 0, values.length); }

    public String toString() { return description("java.nio.FloatBuffer"); }
}
