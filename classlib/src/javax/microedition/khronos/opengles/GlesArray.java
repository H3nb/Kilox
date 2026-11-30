// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import static javax.microedition.khronos.opengles.GL10.*;

import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.nio.ShortBuffer;

final class GlesArray {
    int size;
    int type;
    int stride;
    int offset;
    Buffer client;
    GlesBuffer buffer;
    boolean enabled;

    static int bytes(int type) {
        switch (type) {
            case GL_BYTE: case GL_UNSIGNED_BYTE: return 1;
            case GL_SHORT: case GL_UNSIGNED_SHORT: return 2;
            case GL_FLOAT: case GL_FIXED: return 4;
            default: return 0;
        }
    }

    void set(int size, int type, int stride, Buffer client, GlesBuffer buffer, int offset) {
        this.size = size;
        this.type = type;
        this.stride = stride == 0 ? size * bytes(type) : stride;
        this.client = client;
        this.buffer = buffer;
        this.offset = offset;
    }

    Buffer data() { return buffer == null ? client : buffer.data; }

    boolean contains(int index) {
        Buffer data = data();
        return data != null && offset + (long) index * stride + size * bytes(type) <= GlesBuffer.available(data);
    }

    float component(int index, int part, boolean normalized) {
        Buffer data = data();
        int address = offset + index * stride + part * bytes(type);
        if (data instanceof ByteBuffer) {
            ByteBuffer bytes = (ByteBuffer) data;
            switch (type) {
                case GL_FLOAT: return bytes.getFloat(address);
                case GL_FIXED: return bytes.getInt(address) / 65536.0f;
                case GL_SHORT: return scale(bytes.getShort(address), 32767, normalized);
                case GL_UNSIGNED_BYTE: return scale(bytes.get(address) & 255, 255, normalized);
                default: return scale(bytes.get(address), 127, normalized);
            }
        }
        if (data instanceof FloatBuffer) return ((FloatBuffer) data).get(address / 4);
        if (data instanceof ShortBuffer) return scale(((ShortBuffer) data).get(address / 2), 32767, normalized);
        return ((IntBuffer) data).get(address / 4) / 65536.0f;
    }

    private static float scale(int value, int max, boolean normalized) {
        if (!normalized) return value;
        return value < -max ? -1.0f : (float) value / max;
    }
}
