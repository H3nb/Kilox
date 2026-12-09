// SPDX-License-Identifier: GPL-3.0-only
package java.security;

/**
 * Clean-room JSR-177 SATSA Crypto MessageDigest supporting MD5 (RFC 1321)
 * and SHA-1 (FIPS 180-4).
 */
public class MessageDigest {
    private static final int MODE_MD5 = 0;
    private static final int MODE_SHA1 = 1;

    private static final int[] MD5_SHIFT = {
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21
    };

    private static final int[] MD5_K = {
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
        0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
        0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
        0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
        0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
        0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
        0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
        0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391
    };

    private final int mode;
    private final byte[] block = new byte[64];
    private final int[] state = new int[5];
    private final int[] work = new int[80];
    private int blockPos;
    private long totalBytes;

    private MessageDigest(int mode) {
        this.mode = mode;
        reset();
    }

    public static MessageDigest getInstance(String algorithm) throws NoSuchAlgorithmException {
        if (algorithm == null) {
            throw new NoSuchAlgorithmException("null");
        }
        String upper = algorithm.toUpperCase();
        if ("MD5".equals(upper)) {
            return new MessageDigest(MODE_MD5);
        }
        if ("SHA-1".equals(upper) || "SHA1".equals(upper) || "SHA".equals(upper)) {
            return new MessageDigest(MODE_SHA1);
        }
        throw new NoSuchAlgorithmException(algorithm);
    }

    public void update(byte[] input, int offset, int len) {
        if (input == null) {
            throw new NullPointerException();
        }
        if (offset < 0 || len < 0 || offset > input.length - len) {
            throw new ArrayIndexOutOfBoundsException();
        }
        totalBytes += len;
        int pos = offset;
        int rem = len;
        if (blockPos > 0) {
            int need = 64 - blockPos;
            int take = rem < need ? rem : need;
            System.arraycopy(input, pos, block, blockPos, take);
            blockPos += take;
            pos += take;
            rem -= take;
            if (blockPos == 64) {
                compress(block, 0);
                blockPos = 0;
            }
        }
        while (rem >= 64) {
            compress(input, pos);
            pos += 64;
            rem -= 64;
        }
        if (rem > 0) {
            System.arraycopy(input, pos, block, 0, rem);
            blockPos = rem;
        }
    }

    public int digest(byte[] buf, int offset, int len) throws DigestException {
        if (buf == null) {
            throw new NullPointerException();
        }
        int outLen = mode == MODE_MD5 ? 16 : 20;
        if (len < outLen) {
            throw new DigestException("buffer too small");
        }
        if (offset < 0 || offset > buf.length - outLen) {
            throw new ArrayIndexOutOfBoundsException();
        }
        long bitLen = totalBytes << 3;
        block[blockPos++] = (byte) 0x80;
        if (blockPos > 56) {
            while (blockPos < 64) {
                block[blockPos++] = 0;
            }
            compress(block, 0);
            blockPos = 0;
        }
        while (blockPos < 56) {
            block[blockPos++] = 0;
        }
        if (mode == MODE_MD5) {
            for (int i = 0; i < 8; i++) {
                block[56 + i] = (byte) (bitLen >>> (i * 8));
            }
            compress(block, 0);
            for (int i = 0; i < 4; i++) {
                int w = state[i];
                int base = offset + i * 4;
                buf[base] = (byte) w;
                buf[base + 1] = (byte) (w >>> 8);
                buf[base + 2] = (byte) (w >>> 16);
                buf[base + 3] = (byte) (w >>> 24);
            }
        } else {
            for (int i = 0; i < 8; i++) {
                block[56 + i] = (byte) (bitLen >>> ((7 - i) * 8));
            }
            compress(block, 0);
            for (int i = 0; i < 5; i++) {
                int w = state[i];
                int base = offset + i * 4;
                buf[base] = (byte) (w >>> 24);
                buf[base + 1] = (byte) (w >>> 16);
                buf[base + 2] = (byte) (w >>> 8);
                buf[base + 3] = (byte) w;
            }
        }
        reset();
        return outLen;
    }

    public void reset() {
        blockPos = 0;
        totalBytes = 0L;
        if (mode == MODE_MD5) {
            state[0] = 0x67452301;
            state[1] = 0xefcdab89;
            state[2] = 0x98badcfe;
            state[3] = 0x10325476;
            state[4] = 0;
        } else {
            state[0] = 0x67452301;
            state[1] = 0xefcdab89;
            state[2] = 0x98badcfe;
            state[3] = 0x10325476;
            state[4] = 0xc3d2e1f0;
        }
    }

    private void compress(byte[] src, int off) {
        if (mode == MODE_MD5) {
            compressMd5(src, off);
        } else {
            compressSha1(src, off);
        }
    }

    private void compressMd5(byte[] src, int off) {
        for (int i = 0; i < 16; i++) {
            int j = off + i * 4;
            work[i] = (src[j] & 0xff)
                | ((src[j + 1] & 0xff) << 8)
                | ((src[j + 2] & 0xff) << 16)
                | ((src[j + 3] & 0xff) << 24);
        }
        int a = state[0];
        int b = state[1];
        int c = state[2];
        int d = state[3];
        for (int i = 0; i < 64; i++) {
            int f;
            int g;
            if (i < 16) {
                f = (b & c) | ((~b) & d);
                g = i;
            } else if (i < 32) {
                f = (d & b) | ((~d) & c);
                g = (5 * i + 1) & 15;
            } else if (i < 48) {
                f = b ^ c ^ d;
                g = (3 * i + 5) & 15;
            } else {
                f = c ^ (b | (~d));
                g = (7 * i) & 15;
            }
            int sum = a + f + MD5_K[i] + work[g];
            int s = MD5_SHIFT[i];
            int rot = (sum << s) | (sum >>> (32 - s));
            a = d;
            d = c;
            c = b;
            b = b + rot;
        }
        state[0] += a;
        state[1] += b;
        state[2] += c;
        state[3] += d;
    }

    private void compressSha1(byte[] src, int off) {
        for (int i = 0; i < 16; i++) {
            int j = off + i * 4;
            work[i] = ((src[j] & 0xff) << 24)
                | ((src[j + 1] & 0xff) << 16)
                | ((src[j + 2] & 0xff) << 8)
                | (src[j + 3] & 0xff);
        }
        for (int i = 16; i < 80; i++) {
            int t = work[i - 3] ^ work[i - 8] ^ work[i - 14] ^ work[i - 16];
            work[i] = (t << 1) | (t >>> 31);
        }
        int a = state[0];
        int b = state[1];
        int c = state[2];
        int d = state[3];
        int e = state[4];
        for (int i = 0; i < 80; i++) {
            int f;
            int k;
            if (i < 20) {
                f = (b & c) | ((~b) & d);
                k = 0x5a827999;
            } else if (i < 40) {
                f = b ^ c ^ d;
                k = 0x6ed9eba1;
            } else if (i < 60) {
                f = (b & c) | (b & d) | (c & d);
                k = 0x8f1bbcdc;
            } else {
                f = b ^ c ^ d;
                k = 0xca62c1d6;
            }
            int temp = ((a << 5) | (a >>> 27)) + f + e + k + work[i];
            e = d;
            d = c;
            c = (b << 30) | (b >>> 2);
            b = a;
            a = temp;
        }
        state[0] += a;
        state[1] += b;
        state[2] += c;
        state[3] += d;
        state[4] += e;
    }
}
