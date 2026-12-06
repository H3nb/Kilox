// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Clean-room DirectGraphics implementation delegating pixel rasterization to
 * Kilox's NativeRegistry (backed by `kilox-graphics::nokia`).
 */
final class DirectGraphicsImpl implements DirectGraphics {
    private final Graphics graphics;

    DirectGraphicsImpl(Graphics graphics) {
        this.graphics = graphics;
    }

    public void setARGBColor(int argbColor) {
        nativeSetARGBColor(this.graphics, argbColor);
    }

    public int getAlphaComponent() {
        return nativeGetAlphaComponent(this.graphics);
    }

    public int getNativePixelFormat() {
        return TYPE_INT_8888_ARGB;
    }

    public void drawImage(Image img, int x, int y, int anchor, int manipulation) {
        if (img == null) {
            throw new NullPointerException();
        }
        nativeDrawImage(this.graphics, img, x, y, anchor, manipulation);
    }

    public void drawTriangle(int x1, int y1, int x2, int y2, int x3, int y3, int argbColor) {
        nativeDrawTriangle(this.graphics, x1, y1, x2, y2, x3, y3, argbColor, false);
    }

    public void fillTriangle(int x1, int y1, int x2, int y2, int x3, int y3, int argbColor) {
        nativeDrawTriangle(this.graphics, x1, y1, x2, y2, x3, y3, argbColor, true);
    }

    public void drawPolygon(
        int[] xPoints,
        int xOffset,
        int[] yPoints,
        int yOffset,
        int nPoints,
        int argbColor
    ) {
        if (xPoints == null || yPoints == null) {
            throw new NullPointerException();
        }
        if (nPoints < 0
                || xOffset < 0
                || yOffset < 0
                || xOffset > xPoints.length - nPoints
                || yOffset > yPoints.length - nPoints) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (nPoints < 2) {
            return;
        }
        for (int i = 0; i < nPoints; i++) {
            int next = (i + 1) % nPoints;
            int x1 = xPoints[xOffset + i];
            int y1 = yPoints[yOffset + i];
            int x2 = xPoints[xOffset + next];
            int y2 = yPoints[yOffset + next];
            nativeDrawTriangle(this.graphics, x1, y1, x2, y2, x2, y2, argbColor, false);
        }
    }

    public void fillPolygon(
        int[] xPoints,
        int xOffset,
        int[] yPoints,
        int yOffset,
        int nPoints,
        int argbColor
    ) {
        nativeFillPolygon(this.graphics, xPoints, xOffset, yPoints, yOffset, nPoints, argbColor);
    }

    public void drawPixels(
        int[] pixels,
        boolean transparency,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int manipulation,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        nativeDrawIntPixels(
            this.graphics,
            pixels,
            transparency,
            offset,
            scanlength,
            x,
            y,
            width,
            height,
            manipulation,
            format
        );
    }

    public void drawPixels(
        short[] pixels,
        boolean transparency,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int manipulation,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        nativeDrawShortPixels(
            this.graphics,
            pixels,
            transparency,
            offset,
            scanlength,
            x,
            y,
            width,
            height,
            manipulation,
            format
        );
    }

    public void drawPixels(
        byte[] pixels,
        byte[] transparencyMask,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int manipulation,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        if (width < 0 || height < 0) {
            throw new IllegalArgumentException();
        }
        if (!isSupportedByteFormat(format) || !isValidManipulation(manipulation)) {
            throw new IllegalArgumentException();
        }
        if (width == 0 || height == 0) {
            return;
        }
        if (width > Integer.MAX_VALUE / height) {
            throw new IllegalArgumentException();
        }
        int[] argb = new int[width * height];
        boolean hasAlpha = transparencyMask != null;
        if (format == TYPE_BYTE_8_GRAY || format == TYPE_BYTE_332_RGB) {
            for (int row = 0; row < height; row++) {
                int srcRow = offset + row * scanlength;
                int dstRow = row * width;
                for (int col = 0; col < width; col++) {
                    int idx = srcRow + col;
                    int b = pixels[idx] & 0xff;
                    int rgb;
                    if (format == TYPE_BYTE_8_GRAY) {
                        rgb = (b << 16) | (b << 8) | b;
                    } else {
                        int r = (((b >> 5) & 7) * 255 + 3) / 7;
                        int g = (((b >> 2) & 7) * 255 + 3) / 7;
                        int bl = ((b & 3) * 255 + 1) / 3;
                        rgb = (r << 16) | (g << 8) | bl;
                    }
                    int a = hasAlpha ? (transparencyMask[idx] & 0xff) : 0xff;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        } else if (format == TYPE_BYTE_1_GRAY) {
            for (int row = 0; row < height; row++) {
                int dstRow = row * width;
                for (int col = 0; col < width; col++) {
                    int bitPos = offset + row * scanlength + col;
                    if (bitPos < 0) {
                        throw new ArrayIndexOutOfBoundsException();
                    }
                    int byteIdx = bitPos >> 3;
                    int mask = 1 << (7 - (bitPos & 7));
                    int rgb = (pixels[byteIdx] & mask) != 0 ? 0x000000 : 0xffffff;
                    int a = (!hasAlpha || (transparencyMask[byteIdx] & mask) != 0) ? 0xff : 0x00;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        } else if (format == TYPE_BYTE_1_GRAY_VERTICAL) {
            for (int row = 0; row < height; row++) {
                int dstRow = row * width;
                int band = row >> 3;
                int mask = 1 << (row & 7);
                int srcRow = offset + band * scanlength;
                for (int col = 0; col < width; col++) {
                    int byteIdx = srcRow + col;
                    int rgb = (pixels[byteIdx] & mask) != 0 ? 0x000000 : 0xffffff;
                    int a = (!hasAlpha || (transparencyMask[byteIdx] & mask) != 0) ? 0xff : 0x00;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        } else if (format == TYPE_BYTE_2_GRAY) {
            for (int row = 0; row < height; row++) {
                int dstRow = row * width;
                for (int col = 0; col < width; col++) {
                    int pixPos = offset + row * scanlength + col;
                    if (pixPos < 0) {
                        throw new ArrayIndexOutOfBoundsException();
                    }
                    int byteIdx = pixPos >> 2;
                    int shift = 6 - ((pixPos & 3) << 1);
                    int v = (pixels[byteIdx] >>> shift) & 3;
                    int gray = v * 85;
                    int rgb = (gray << 16) | (gray << 8) | gray;
                    int a = hasAlpha ? (((transparencyMask[byteIdx] >>> shift) & 3) * 85) : 0xff;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        } else {
            // TYPE_BYTE_4_GRAY
            for (int row = 0; row < height; row++) {
                int dstRow = row * width;
                for (int col = 0; col < width; col++) {
                    int pixPos = offset + row * scanlength + col;
                    if (pixPos < 0) {
                        throw new ArrayIndexOutOfBoundsException();
                    }
                    int byteIdx = pixPos >> 1;
                    int shift = ((pixPos & 1) == 0) ? 4 : 0;
                    int v = (pixels[byteIdx] >>> shift) & 0x0f;
                    int gray = v * 17;
                    int rgb = (gray << 16) | (gray << 8) | gray;
                    int a = hasAlpha ? (((transparencyMask[byteIdx] >>> shift) & 0x0f) * 17) : 0xff;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        }
        nativeDrawIntPixels(
            this.graphics,
            argb,
            hasAlpha,
            0,
            width,
            x,
            y,
            width,
            height,
            manipulation,
            TYPE_INT_8888_ARGB
        );
    }

    public void getPixels(
        int[] pixels,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        nativeGetIntPixels(this.graphics, pixels, offset, scanlength, x, y, width, height, format);
    }

    public void getPixels(
        short[] pixels,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        nativeGetShortPixels(this.graphics, pixels, offset, scanlength, x, y, width, height, format);
    }

    public void getPixels(
        byte[] pixels,
        byte[] transparencyMask,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    ) {
        if (pixels == null) {
            throw new NullPointerException();
        }
        if (width < 0 || height < 0 || !isSupportedByteFormat(format)) {
            throw new IllegalArgumentException();
        }
        if (width == 0 || height == 0) {
            return;
        }
        if (width > Integer.MAX_VALUE / height) {
            throw new IllegalArgumentException();
        }
        validateByteDestination(pixels, transparencyMask, offset, scanlength, width, height, format);
        int[] argb = new int[width * height];
        nativeGetIntPixels(this.graphics, argb, 0, width, x, y, width, height, TYPE_INT_8888_ARGB);
        if (format == TYPE_BYTE_8_GRAY || format == TYPE_BYTE_332_RGB) {
            for (int row = 0; row < height; row++) {
                int dstRow = offset + row * scanlength;
                int srcRow = row * width;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int r = (px >> 16) & 0xff;
                    int g = (px >> 8) & 0xff;
                    int bl = px & 0xff;
                    if (format == TYPE_BYTE_8_GRAY) {
                        pixels[dstRow + col] = (byte) ((r + g + bl) / 3);
                    } else {
                        int r3 = (r * 7 + 127) / 255;
                        int g3 = (g * 7 + 127) / 255;
                        int b2 = (bl * 3 + 127) / 255;
                        pixels[dstRow + col] = (byte) ((r3 << 5) | (g3 << 2) | b2);
                    }
                    if (transparencyMask != null) {
                        transparencyMask[dstRow + col] = (byte) ((px >>> 24) & 0xff);
                    }
                }
            }
        } else if (format == TYPE_BYTE_1_GRAY) {
            for (int row = 0; row < height; row++) {
                int srcRow = row * width;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int gray = (((px >> 16) & 0xff) + ((px >> 8) & 0xff) + (px & 0xff)) / 3;
                    int bitPos = offset + row * scanlength + col;
                    int byteIdx = bitPos >> 3;
                    int mask = 1 << (7 - (bitPos & 7));
                    if (gray < 128) {
                        pixels[byteIdx] = (byte) (pixels[byteIdx] | mask);
                    } else {
                        pixels[byteIdx] = (byte) (pixels[byteIdx] & ~mask);
                    }
                    if (transparencyMask != null) {
                        if (((px >>> 24) & 0xff) >= 128) {
                            transparencyMask[byteIdx] = (byte) (transparencyMask[byteIdx] | mask);
                        } else {
                            transparencyMask[byteIdx] = (byte) (transparencyMask[byteIdx] & ~mask);
                        }
                    }
                }
            }
        } else if (format == TYPE_BYTE_1_GRAY_VERTICAL) {
            for (int row = 0; row < height; row++) {
                int srcRow = row * width;
                int band = row >> 3;
                int mask = 1 << (row & 7);
                int dstRow = offset + band * scanlength;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int gray = (((px >> 16) & 0xff) + ((px >> 8) & 0xff) + (px & 0xff)) / 3;
                    int byteIdx = dstRow + col;
                    if (gray < 128) {
                        pixels[byteIdx] = (byte) (pixels[byteIdx] | mask);
                    } else {
                        pixels[byteIdx] = (byte) (pixels[byteIdx] & ~mask);
                    }
                    if (transparencyMask != null) {
                        if (((px >>> 24) & 0xff) >= 128) {
                            transparencyMask[byteIdx] = (byte) (transparencyMask[byteIdx] | mask);
                        } else {
                            transparencyMask[byteIdx] = (byte) (transparencyMask[byteIdx] & ~mask);
                        }
                    }
                }
            }
        } else if (format == TYPE_BYTE_2_GRAY) {
            for (int row = 0; row < height; row++) {
                int srcRow = row * width;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int gray = (((px >> 16) & 0xff) + ((px >> 8) & 0xff) + (px & 0xff)) / 3;
                    int v = (gray * 3 + 127) / 255;
                    int pixPos = offset + row * scanlength + col;
                    int byteIdx = pixPos >> 2;
                    int shift = 6 - ((pixPos & 3) << 1);
                    int clearMask = ~(3 << shift);
                    pixels[byteIdx] = (byte) ((pixels[byteIdx] & clearMask) | (v << shift));
                    if (transparencyMask != null) {
                        int a = (((px >>> 24) & 0xff) * 3 + 127) / 255;
                        transparencyMask[byteIdx] = (byte) ((transparencyMask[byteIdx] & clearMask) | (a << shift));
                    }
                }
            }
        } else {
            // TYPE_BYTE_4_GRAY
            for (int row = 0; row < height; row++) {
                int srcRow = row * width;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int gray = (((px >> 16) & 0xff) + ((px >> 8) & 0xff) + (px & 0xff)) / 3;
                    int v = (gray * 15 + 127) / 255;
                    int pixPos = offset + row * scanlength + col;
                    int byteIdx = pixPos >> 1;
                    int shift = ((pixPos & 1) == 0) ? 4 : 0;
                    int clearMask = ~(0x0f << shift);
                    pixels[byteIdx] = (byte) ((pixels[byteIdx] & clearMask) | (v << shift));
                    if (transparencyMask != null) {
                        int a = (((px >>> 24) & 0xff) * 15 + 127) / 255;
                        transparencyMask[byteIdx] = (byte) ((transparencyMask[byteIdx] & clearMask) | (a << shift));
                    }
                }
            }
        }
    }

    private static boolean isSupportedByteFormat(int format) {
        return format == TYPE_BYTE_1_GRAY
            || format == TYPE_BYTE_1_GRAY_VERTICAL
            || format == TYPE_BYTE_2_GRAY
            || format == TYPE_BYTE_4_GRAY
            || format == TYPE_BYTE_8_GRAY
            || format == TYPE_BYTE_332_RGB;
    }

    private static boolean isValidManipulation(int manipulation) {
        int rotation = manipulation & ~(FLIP_HORIZONTAL | FLIP_VERTICAL);
        return rotation == 0 || rotation == ROTATE_90 || rotation == ROTATE_180 || rotation == ROTATE_270;
    }

    private static void validateByteDestination(
        byte[] pixels,
        byte[] transparencyMask,
        int offset,
        int scanlength,
        int width,
        int height,
        int format
    ) {
        int pixelsLen = pixels.length;
        int maskLen = transparencyMask != null ? transparencyMask.length : pixelsLen;
        if (format == TYPE_BYTE_1_GRAY_VERTICAL) {
            int bands = (height + 7) >> 3;
            for (int band = 0; band < bands; band++) {
                long rowStart = (long) offset + (long) band * (long) scanlength;
                long rowEnd = rowStart + (long) (width - 1);
                if (rowStart < 0L || rowEnd >= pixelsLen || rowEnd >= maskLen) {
                    throw new ArrayIndexOutOfBoundsException();
                }
            }
            return;
        }
        int shift = 0;
        if (format == TYPE_BYTE_1_GRAY) {
            shift = 3;
        } else if (format == TYPE_BYTE_2_GRAY) {
            shift = 2;
        } else if (format == TYPE_BYTE_4_GRAY) {
            shift = 1;
        }
        for (int row = 0; row < height; row++) {
            long firstPos = (long) offset + (long) row * (long) scanlength;
            long lastPos = firstPos + (long) (width - 1);
            if (firstPos < 0L || lastPos < 0L) {
                throw new ArrayIndexOutOfBoundsException();
            }
            long firstByte = firstPos >> shift;
            long lastByte = lastPos >> shift;
            if (firstByte < 0L || lastByte >= pixelsLen || lastByte >= maskLen) {
                throw new ArrayIndexOutOfBoundsException();
            }
        }
    }

    private static native void nativeSetARGBColor(Graphics g, int argb);

    private static native int nativeGetAlphaComponent(Graphics g);

    private static native void nativeDrawImage(
        Graphics g, Image img, int x, int y, int anchor, int manipulation
    );

    private static native void nativeDrawTriangle(
        Graphics g, int x1, int y1, int x2, int y2, int x3, int y3, int argb, boolean fill
    );

    private static native void nativeFillPolygon(
        Graphics g, int[] xPoints, int xOffset, int[] yPoints, int yOffset, int nPoints, int argb
    );

    private static native void nativeDrawIntPixels(
        Graphics g,
        int[] pixels,
        boolean transparency,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int manipulation,
        int format
    );

    private static native void nativeDrawShortPixels(
        Graphics g,
        short[] pixels,
        boolean transparency,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int manipulation,
        int format
    );

    private static native void nativeGetIntPixels(
        Graphics g,
        int[] pixels,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    );

    private static native void nativeGetShortPixels(
        Graphics g,
        short[] pixels,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    );
}
