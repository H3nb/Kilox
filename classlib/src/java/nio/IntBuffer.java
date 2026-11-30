// SPDX-License-Identifier: GPL-3.0-only
package java.nio;

public class IntBuffer extends Buffer implements Comparable {
    private IntBuffer(Object storage, int offset, int capacity, int position, int limit, boolean direct) {
        super(storage, offset, capacity, position, limit, direct);
    }

    IntBuffer(byte[] bytes, int offset, int capacity, boolean direct) {
        this(bytes, offset, capacity, 0, capacity, direct);
    }

    public static IntBuffer wrap(int[] array) { return wrap(array, 0, array.length); }

    public static IntBuffer wrap(int[] array, int offset, int length) {
        checkRange(offset, length, array.length);
        return new IntBuffer(array, 0, array.length, offset, offset + length, false);
    }

    public IntBuffer slice() {
        int start = offset + position() * (hasArray() ? 1 : 4);
        return new IntBuffer(storage, start, remaining(), 0, remaining(), direct);
    }

    public boolean isDirect() { return direct; }
    public final boolean hasArray() { return storage instanceof int[]; }

    public final int[] array() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return (int[]) storage;
    }

    public final int arrayOffset() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return offset;
    }

    private int read(int index) {
        if (hasArray()) return ((int[]) storage)[offset + index];
        return readBytes((byte[]) storage, offset + index * 4, 4);
    }

    private void write(int index, int value) {
        if (hasArray()) {
            ((int[]) storage)[offset + index] = value;
        } else {
            writeBytes((byte[]) storage, offset + index * 4, 4, value);
        }
    }

    public int get() { return read(readIndex(1)); }
    public int get(int index) { return read(checkedIndex(index, 1)); }
    public IntBuffer put(int value) {
        write(writeIndex(1), value);
        return this;
    }

    public IntBuffer put(int index, int value) {
        write(checkedIndex(index, 1), value);
        return this;
    }

    public IntBuffer get(int[] target, int start, int length) {
        checkRange(start, length, target.length);
        int position = readIndex(length);
        if (hasArray()) {
            System.arraycopy(storage, offset + position, target, start, length);
        } else {
            for (int i = 0; i < length; i++) target[start + i] = read(position + i);
        }
        return this;
    }

    public IntBuffer put(int[] values, int start, int length) {
        checkRange(start, length, values.length);
        int position = writeIndex(length);
        if (hasArray()) {
            System.arraycopy(values, start, storage, offset + position, length);
        } else {
            for (int i = 0; i < length; i++) write(position + i, values[start + i]);
        }
        return this;
    }

    public IntBuffer put(IntBuffer source) {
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
        return other instanceof IntBuffer && compareTo(other) == 0;
    }

    public int compareTo(Object other) {
        IntBuffer source = (IntBuffer) other;
        int length = remaining() < source.remaining() ? remaining() : source.remaining();
        for (int i = 0; i < length; i++) {
            int left = read(position() + i);
            int right = source.read(source.position() + i);
            if (left != right) return left < right ? -1 : 1;
        }
        return compareLength(source);
    }

    public int hashCode() {
        int hash = 1;
        for (int i = limit() - 1; i >= position(); i--) hash = 31 * hash + get(i);
        return hash;
    }

    public IntBuffer get(int[] target) { return get(target, 0, target.length); }

    public final IntBuffer put(int[] values) { return put(values, 0, values.length); }

    public String toString() { return description("java.nio.IntBuffer"); }
}
