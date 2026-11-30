// SPDX-License-Identifier: GPL-3.0-only
package java.nio;

public class ByteBuffer extends Buffer implements Comparable {
    ByteBuffer(byte[] data, int offset, int capacity, int position, int limit, boolean direct) {
        super(data, offset, capacity, position, limit, direct);
    }

    public static ByteBuffer allocateDirect(int capacity) {
        if (capacity < 0) throw new IllegalArgumentException();
        return new ByteBuffer(new byte[capacity], 0, capacity, 0, capacity, true);
    }

    public static ByteBuffer wrap(byte[] array) { return wrap(array, 0, array.length); }

    public static ByteBuffer wrap(byte[] array, int offset, int length) {
        checkRange(offset, length, array.length);
        return new ByteBuffer(array, 0, array.length, offset, offset + length, false);
    }

    public ByteBuffer slice() {
        return new ByteBuffer(data(), offset + position(), remaining(), 0, remaining(), direct);
    }

    public boolean isDirect() { return direct; }
    public final boolean hasArray() { return !direct; }

    public final byte[] array() {
        if (direct) throw new UnsupportedOperationException();
        return data();
    }

    public final int arrayOffset() {
        if (direct) throw new UnsupportedOperationException();
        return offset;
    }

    private byte[] data() { return (byte[]) storage; }

    public byte get() { return data()[offset + readIndex(1)]; }
    public byte get(int index) { return data()[offset + checkedIndex(index, 1)]; }
    public ByteBuffer put(byte value) {
        data()[offset + writeIndex(1)] = value;
        return this;
    }

    public ByteBuffer put(int index, byte value) {
        data()[offset + checkedIndex(index, 1)] = value;
        return this;
    }

    public ByteBuffer get(byte[] target, int start, int length) {
        checkRange(start, length, target.length);
        System.arraycopy(data(), offset + readIndex(length), target, start, length);
        return this;
    }

    public ByteBuffer put(byte[] values, int start, int length) {
        checkRange(start, length, values.length);
        System.arraycopy(values, start, data(), offset + writeIndex(length), length);
        return this;
    }

    public ByteBuffer put(ByteBuffer source) {
        if (source == this) throw new IllegalArgumentException();
        int length = source.remaining();
        int target = writeIndex(length);
        System.arraycopy(source.data(), source.offset + source.position(), data(), offset + target, length);
        source.position(source.limit());
        return this;
    }

    public short getShort() { return (short) readBytes(data(), offset + readIndex(2), 2); }
    public short getShort(int index) { return (short) readBytes(data(), offset + checkedIndex(index, 2), 2); }
    public int getInt() { return readBytes(data(), offset + readIndex(4), 4); }
    public int getInt(int index) { return readBytes(data(), offset + checkedIndex(index, 4), 4); }
    public float getFloat() { return Float.intBitsToFloat(getInt()); }
    public float getFloat(int index) { return Float.intBitsToFloat(getInt(index)); }

    public ByteBuffer putShort(short value) {
        writeBytes(data(), offset + writeIndex(2), 2, value);
        return this;
    }

    public ByteBuffer putShort(int index, short value) {
        writeBytes(data(), offset + checkedIndex(index, 2), 2, value);
        return this;
    }

    public ByteBuffer putInt(int value) {
        writeBytes(data(), offset + writeIndex(4), 4, value);
        return this;
    }

    public ByteBuffer putInt(int index, int value) {
        writeBytes(data(), offset + checkedIndex(index, 4), 4, value);
        return this;
    }

    public ByteBuffer putFloat(float value) { return putInt(Float.floatToIntBits(value)); }
    public ByteBuffer putFloat(int index, float value) { return putInt(index, Float.floatToIntBits(value)); }

    public ShortBuffer asShortBuffer() { return new ShortBuffer(data(), offset + position(), remaining() / 2, direct); }
    public IntBuffer asIntBuffer() { return new IntBuffer(data(), offset + position(), remaining() / 4, direct); }
    public FloatBuffer asFloatBuffer() { return new FloatBuffer(data(), offset + position(), remaining() / 4, direct); }

    public boolean equals(Object other) {
        return other instanceof ByteBuffer && compareTo(other) == 0;
    }

    public int compareTo(Object other) {
        ByteBuffer source = (ByteBuffer) other;
        int length = remaining() < source.remaining() ? remaining() : source.remaining();
        for (int i = 0; i < length; i++) {
            int difference = get(position() + i) - source.get(source.position() + i);
            if (difference != 0) return difference;
        }
        return compareLength(source);
    }

    public int hashCode() {
        int hash = 1;
        for (int i = limit() - 1; i >= position(); i--) hash = 31 * hash + get(i);
        return hash;
    }

    public ByteBuffer get(byte[] target) { return get(target, 0, target.length); }

    public final ByteBuffer put(byte[] values) { return put(values, 0, values.length); }

    public String toString() { return description("java.nio.ByteBuffer"); }
}
