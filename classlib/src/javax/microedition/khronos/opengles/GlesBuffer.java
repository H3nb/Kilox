// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.nio.ShortBuffer;

final class GlesBuffer {
    ByteBuffer data;
    boolean bound;
    int usage = GL11.GL_STATIC_DRAW;

    static Buffer view(Buffer source) {
        if (source instanceof ByteBuffer) return ((ByteBuffer) source).slice();
        if (source instanceof ShortBuffer) return ((ShortBuffer) source).slice();
        if (source instanceof IntBuffer) return ((IntBuffer) source).slice();
        if (source instanceof FloatBuffer) return ((FloatBuffer) source).slice();
        throw new IllegalArgumentException();
    }

    static int width(Buffer value) {
        return value instanceof ByteBuffer ? 1 : value instanceof ShortBuffer ? 2 : 4;
    }

    static long available(Buffer value) { return (long) value.remaining() * width(value); }

    static void upload(ByteBuffer target, int offset, int length, Buffer source) {
        int width = width(source);
        int position = source.position();
        int packed = 0;
        for (int i = 0; i < length; i++) {
            if (i % width == 0) {
                if (source instanceof ByteBuffer) packed = ((ByteBuffer) source).get(position++);
                else if (source instanceof ShortBuffer) packed = ((ShortBuffer) source).get(position++);
                else if (source instanceof IntBuffer) packed = ((IntBuffer) source).get(position++);
                else packed = Float.floatToIntBits(((FloatBuffer) source).get(position++));
            }
            target.put(offset + i, (byte) (packed >>> ((i % width) * 8)));
        }
    }
}
