// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import static javax.microedition.khronos.opengles.GL10.*;

import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.nio.ShortBuffer;

final class GlesPixels {
    static int components(int format) {
        switch (format) {
            case GL_ALPHA: case GL_LUMINANCE: return 1;
            case GL_LUMINANCE_ALPHA: return 2;
            case GL_RGB: return 3;
            case GL_RGBA: return 4;
            default: return 0;
        }
    }

    static boolean packed(int type) {
        return type == GL_UNSIGNED_SHORT_5_6_5 || type == GL_UNSIGNED_SHORT_4_4_4_4
                || type == GL_UNSIGNED_SHORT_5_5_5_1;
    }

    static void validate(Buffer input, int width, int height, int components, int type, int alignment) {
        if (!(input instanceof ByteBuffer) && !(packed(type) && input instanceof ShortBuffer)) {
            throw new IllegalArgumentException();
        }
        if (width == 0 || height == 0) return;
        int rowBytes = width * (packed(type) ? 2 : components);
        int stride = (rowBytes + alignment - 1) & -alignment;
        if (GlesBuffer.available(input) < (height - 1) * stride + rowBytes) {
            throw new IllegalArgumentException();
        }
    }

    static void copy(Buffer input, byte[] output, int dest, int destStride, int width, int height,
            int components, int type, int alignment) {
        if (width == 0 || height == 0) return;
        if (type == GL_UNSIGNED_BYTE) {
            int row = width * components;
            int stride = (row + alignment - 1) & -alignment;
            ByteBuffer bytes = ((ByteBuffer) input).slice();
            for (int y = 0; y < height; y++) {
                bytes.position(y * stride);
                bytes.get(output, dest + y * destStride, row);
            }
            return;
        }
        int stride = (width * 2 + alignment - 1) & -alignment;
        ByteBuffer bytes = input instanceof ByteBuffer ? (ByteBuffer) input : null;
        ShortBuffer words = input instanceof ShortBuffer ? (ShortBuffer) input : null;
        for (int y = 0; y < height; y++) {
            int row = dest + y * destStride;
            for (int x = 0; x < width; x++) {
                int offset = y * stride + x * 2;
                int value = bytes != null ? bytes.getShort(bytes.position() + offset) & 65535
                        : words.get(words.position() + offset / 2) & 65535;
                unpack(value, type, output, row + x * components);
            }
        }
    }

    private static void unpack(int value, int type, byte[] output, int at) {
        if (type == GL_UNSIGNED_SHORT_5_6_5) {
            output[at] = five(value >>> 11);
            int green = (value >>> 5) & 63;
            output[at + 1] = (byte) ((green << 2) | (green >>> 4));
            output[at + 2] = five(value & 31);
        } else if (type == GL_UNSIGNED_SHORT_4_4_4_4) {
            for (int c = 0; c < 4; c++) output[at + c] = (byte) (((value >>> (12 - c * 4)) & 15) * 17);
        } else {
            output[at] = five(value >>> 11);
            output[at + 1] = five((value >>> 6) & 31);
            output[at + 2] = five((value >>> 1) & 31);
            output[at + 3] = (byte) (-(value & 1));
        }
    }

    private static byte five(int value) { return (byte) ((value << 3) | (value >>> 2)); }
}
