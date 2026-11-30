// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

import java.io.IOException;

/** Maps PNG color types and transparency to JSR-184 Image2D formats. */
final class M3gPng {
    private static final byte[] SIGNATURE = {
        (byte) 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a
    };
    private static final int TRANSPARENCY = 0x74524e53; // tRNS
    private static final int IMAGE_DATA = 0x49444154; // IDAT

    private M3gPng() {}

    static int imageFormat(byte[] bytes, int offset) throws IOException {
        if (SIGNATURE.length > bytes.length - offset) return Image2D.RGBA;
        for (int i = 0; i < SIGNATURE.length; i++) {
            if (bytes[offset + i] != SIGNATURE[i]) return Image2D.RGBA;
        }
        // The image decoder validates IHDR and the PNG pixel stream.
        if (bytes.length - offset < 33) throw new IOException("Truncated PNG header");
        int colorType = bytes[offset + 25] & 0xff;
        if (colorType == 4) return Image2D.LUMINANCE_ALPHA;
        if (colorType == 6) return Image2D.RGBA;
        if (colorType != 0 && colorType != 2 && colorType != 3) {
            throw new IOException("Invalid PNG color type");
        }

        boolean transparent = false;
        int pos = offset + 33;
        while (bytes.length - pos >= 12) {
            int size = readInt(bytes, pos);
            if (size < 0 || size > bytes.length - pos - 12) {
                throw new IOException("Invalid PNG chunk length");
            }
            int type = readInt(bytes, pos + 4);
            if (type == TRANSPARENCY) {
                transparent = true;
                break;
            }
            if (type == IMAGE_DATA) break;
            pos += 12 + size;
        }
        if (colorType == 0) return transparent ? Image2D.LUMINANCE_ALPHA : Image2D.LUMINANCE;
        return transparent ? Image2D.RGBA : Image2D.RGB;
    }

    private static int readInt(byte[] bytes, int offset) {
        return (bytes[offset] << 24) | ((bytes[offset + 1] & 0xff) << 16)
            | ((bytes[offset + 2] & 0xff) << 8) | (bytes[offset + 3] & 0xff);
    }
}
