// SPDX-License-Identifier: GPL-3.0-only
package java.nio;

/** The JSR 239 subset of the NIO buffer cursor contract. */
public abstract class Buffer {
    final Object storage;
    final int offset;
    final boolean direct;
    private final int capacity;
    private int limit;
    private int position;

    Buffer(Object storage, int offset, int capacity, int position, int limit, boolean direct) {
        this.storage = storage;
        this.offset = offset;
        this.capacity = capacity;
        this.position = position;
        this.limit = limit;
        this.direct = direct;
    }

    public final int capacity() { return capacity; }
    public final int position() { return position; }
    public final int limit() { return limit; }
    public final int remaining() { return limit - position; }
    public final boolean hasRemaining() { return position < limit; }

    public final Buffer position(int value) {
        if (value < 0 || value > limit) throw new IllegalArgumentException();
        position = value;
        return this;
    }

    public final Buffer limit(int value) {
        if (value < 0 || value > capacity) throw new IllegalArgumentException();
        limit = value;
        if (position > limit) position = limit;
        return this;
    }

    public final Buffer clear() {
        limit = capacity;
        position = 0;
        return this;
    }

    public final Buffer flip() {
        limit = position;
        position = 0;
        return this;
    }

    public final Buffer rewind() {
        position = 0;
        return this;
    }

    final int readIndex(int size) {
        if (size > remaining()) throw new BufferUnderflowException();
        int index = position;
        position += size;
        return index;
    }

    final int writeIndex(int size) {
        if (size > remaining()) throw new BufferOverflowException();
        int index = position;
        position += size;
        return index;
    }

    final int checkedIndex(int index, int size) {
        checkRange(index, size, limit);
        return index;
    }

    static void checkRange(int offset, int length, int size) {
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
    }

    final int compareLength(Buffer other) {
        return remaining() - other.remaining();
    }

    final String description(String name) {
        return new StringBuffer().append(name).append("[pos=").append(position)
                .append(" lim=").append(limit).append(" cap=").append(capacity).append(']').toString();
    }

    // The emulated device uses little-endian scalar storage. The byte order is
    // shared by a ByteBuffer and its views, independent of the execution host.
    static int readBytes(byte[] data, int at, int count) {
        int value = 0;
        for (int i = 0; i < count; i++) value |= (data[at + i] & 255) << (i * 8);
        return value;
    }

    static void writeBytes(byte[] data, int at, int count, int value) {
        for (int i = 0; i < count; i++) data[at + i] = (byte) (value >>> (i * 8));
    }
}
