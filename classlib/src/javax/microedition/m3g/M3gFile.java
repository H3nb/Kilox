// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

import java.io.IOException;

/** File and section framing for the JSR-184 binary format. */
final class M3gFile {
    private static final byte[] MAGIC = {
        (byte) 0xab, 0x4a, 0x53, 0x52, 0x31, 0x38, 0x34, (byte) 0xbb,
        0x0d, 0x0a, 0x1a, 0x0a
    };
    private static final int SECTION_HEADER_BYTES = 9;
    private static final int SECTION_OVERHEAD = SECTION_HEADER_BYTES + 4;
    private static final int OBJECT_HEADER_BYTES = 5;
    private static final int MIN_HEADER_OBJECT_BYTES = 12;

    private final byte[] bytes;
    private final int end;
    private int nextSection;
    int compression;
    int payloadStart;
    int payloadLength;
    int uncompressedLength;

    static boolean matches(byte[] bytes, int offset) {
        if (MAGIC.length > bytes.length - offset) return false;
        for (int i = 0; i < MAGIC.length; i++) {
            if (MAGIC[i] != bytes[offset + i]) return false;
        }
        return true;
    }

    M3gFile(byte[] bytes, int offset) throws IOException {
        this.bytes = bytes;
        int start = offset + MAGIC.length;
        int headerEnd = readSection(start, bytes.length);
        if (compression != 0 || payloadLength < OBJECT_HEADER_BYTES + MIN_HEADER_OBJECT_BYTES
                || bytes[payloadStart] != 0
                || readInt(bytes, payloadStart + 1) != payloadLength - OBJECT_HEADER_BYTES) {
            throw new IOException("Invalid M3G header section");
        }
        int headerObject = payloadStart + OBJECT_HEADER_BYTES;
        if (bytes[headerObject] != 1 || bytes[headerObject + 1] != 0
                || (bytes[headerObject + 2] != 0 && bytes[headerObject + 2] != 1)
                || bytes[headerEnd - 5] != 0) {
            throw new IOException("Invalid M3G header object");
        }
        int fileLength = readInt(bytes, headerObject + 3);
        if (fileLength < headerEnd - offset || fileLength > bytes.length - offset) {
            throw new IOException("Invalid M3G file size");
        }
        end = offset + fileLength;
        nextSection = headerEnd;
    }

    boolean next() throws IOException {
        if (nextSection == end) return false;
        nextSection = readSection(nextSection, end);
        return true;
    }

    private int readSection(int start, int limit) throws IOException {
        if (limit - start < SECTION_OVERHEAD) throw new IOException("Truncated M3G section");
        compression = bytes[start] & 0xff;
        int sectionLength = readInt(bytes, start + 1);
        uncompressedLength = readInt(bytes, start + 5);
        if (sectionLength < SECTION_OVERHEAD || sectionLength > limit - start
                || uncompressedLength < 0 || compression > 1) {
            throw new IOException("Invalid M3G section");
        }
        payloadStart = start + SECTION_HEADER_BYTES;
        payloadLength = sectionLength - SECTION_OVERHEAD;
        if (compression == 0 && payloadLength != uncompressedLength) {
            throw new IOException("Invalid M3G uncompressed length");
        }
        // JSR-184 covers the section header and stored bytes, before decompression.
        int checksum = start + sectionLength - 4;
        int a = 1;
        int b = 0;
        for (int i = start; i < checksum; i++) {
            a += bytes[i] & 255;
            if (a >= 65521) a -= 65521;
            b += a;
            if (b >= 65521) b -= 65521;
        }
        if (((b << 16) | a) != readInt(bytes, checksum)) {
            throw new IOException("Invalid M3G section checksum");
        }
        return start + sectionLength;
    }

    private static int readInt(byte[] bytes, int offset) {
        return (bytes[offset] & 0xff) | ((bytes[offset + 1] & 0xff) << 8)
            | ((bytes[offset + 2] & 0xff) << 16) | (bytes[offset + 3] << 24);
    }
}
