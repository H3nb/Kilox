// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import static javax.microedition.khronos.opengles.GL10.*;

final class GlesTexture {
    static final int LEVELS = 11;
    static final int MAX_SIZE = 1 << (LEVELS - 1);

    final byte[][] pixels = new byte[LEVELS][];
    final int[] widths = new int[LEVELS];
    final int[] heights = new int[LEVELS];
    final int[] formats = new int[LEVELS];
    int min = GL_NEAREST_MIPMAP_LINEAR;
    int mag = GL_LINEAR;
    int wrapS = GL_REPEAT;
    int wrapT = GL_REPEAT;
    boolean generateMipmaps;
    long revision;
    int completeLevels;

    void define(int level, int width, int height, int format, byte[] data) {
        widths[level] = width;
        heights[level] = height;
        formats[level] = format;
        pixels[level] = data;
    }

    static int half(int size) { return size > 1 ? size / 2 : 1; }

    void changed(int level) {
        revision++;
        int w = widths[0], h = heights[0], format = formats[0];
        completeLevels = 0;
        if (w == 0 || h == 0) return;
        completeLevels = 1;
        int next = 1;
        while (w > 1 || h > 1) {
            w = half(w);
            h = half(h);
            if (level == 0 && generateMipmaps) {
                int components = GlesPixels.components(format);
                byte[] data = new byte[w * h * components];
                KiloxGL.downsample(pixels[next - 1], data, widths[next - 1], heights[next - 1], components);
                define(next, w, h, format, data);
            } else if (widths[next] != w || heights[next] != h || formats[next] != format) {
                return;
            }
            next++;
        }
        completeLevels = next;
    }

    boolean complete() {
        return completeLevels > 1 || completeLevels == 1
                && (min == GL_NEAREST || min == GL_LINEAR || widths[0] == 1 && heights[0] == 1);
    }
}
