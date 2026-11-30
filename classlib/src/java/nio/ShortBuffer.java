// SPDX-License-Identifier: GPL-3.0-only
package java.nio;

public class ShortBuffer extends Buffer implements Comparable {
    private ShortBuffer(Object storage, int offset, int capacity, int position, int limit, boolean direct) {
        super(storage, offset, capacity, position, limit, direct);
    }

    ShortBuffer(byte[] bytes, int offset, int capacity, boolean direct) {
        this(bytes, offset, capacity, 0, capacity, direct);
    }

    public static ShortBuffer wrap(short[] array) { return wrap(array, 0, array.length); }

    public static ShortBuffer wrap(short[] array, int offset, int length) {
        checkRange(offset, length, array.length);
        return new ShortBuffer(array, 0, array.length, offset, offset + length, false);
    }

    public ShortBuffer slice() {
        int start = offset + position() * (hasArray() ? 1 : 2);
        return new ShortBuffer(storage, start, remaining(), 0, remaining(), direct);
    }

    public boolean isDirect() { return direct; }
    public final boolean hasArray() { return storage instanceof short[]; }

    public final short[] array() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return (short[]) storage;
    }

    public final int arrayOffset() {
        if (!hasArray()) throw new UnsupportedOperationException();
        return offset;
    }

    private short read(int index) {
        if (hasArray()) return ((short[]) storage)[offset + index];
        return (short) readBytes((byte[]) storage, offset + index * 2, 2);
    }

    private void write(int index, short value) {
        if (hasArray()) {
            ((short[]) storage)[offset + index] = value;
        } else {
            writeBytes((byte[]) storage, offset + index * 2, 2, value);
        }
    }

    public short get() { return read(readIndex(1)); }
    public short get(int index) { return read(checkedIndex(index, 1)); }
    public ShortBuffer put(short value) {
        write(writeIndex(1), value);
        return this;
    }

    public ShortBuffer put(int index, short value) {
        write(checkedIndex(index, 1), value);
        return this;
    }

    public ShortBuffer get(short[] target, int start, int length) {
        checkRange(start, length, target.length);
        int position = readIndex(length);
        if (hasArray()) {
            System.arraycopy(storage, offset + position, target, start, length);
        } else {
            for (int i = 0; i < length; i++) target[start + i] = read(position + i);
        }
        return this;
    }

    public ShortBuffer put(short[] values, int start, int length) {
        checkRange(start, length, values.length);
        int position = writeIndex(length);
        if (hasArray()) {
            System.arraycopy(values, start, storage, offset + position, length);
        } else {
            for (int i = 0; i < length; i++) write(position + i, values[start + i]);
        }
        return this;
    }

    public ShortBuffer put(ShortBuffer source) {
        if (source == this) throw new IllegalArgumentException();
        int length = source.remaining();
        int position = writeIndex(length);
        int first = source.position();
        boolean array = hasArray();
        if (array == source.hasArray()) {
            int width = array ? 1 : 2;
            System.arraycopy(source.storage, source.offset + first * width,
                    storage, offset + position * width, length * width);
        } else {
            for (int i = 0; i < length; i++) write(position + i, source.read(first + i));
        }
        source.position(source.limit());
        return this;
    }

    public boolean equals(Object other) {
        return other instanceof ShortBuffer && compareTo(other) == 0;
    }

    public int compareTo(Object other) {
        ShortBuffer source = (ShortBuffer) other;
        int length = remaining() < source.remaining() ? remaining() : source.remaining();
        for (int i = 0; i < length; i++) {
            short left = read(position() + i);
            short right = source.read(source.position() + i);
            if (left != right) return left < right ? -1 : 1;
        }
        return compareLength(source);
    }

    public int hashCode() {
        int hash = 1;
        for (int i = limit() - 1; i >= position(); i--) hash = 31 * hash + get(i);
        return hash;
    }

    public ShortBuffer get(short[] target) { return get(target, 0, target.length); }

    public final ShortBuffer put(short[] values) { return put(values, 0, values.length); }

    public String toString() { return description("java.nio.ShortBuffer"); }
}
