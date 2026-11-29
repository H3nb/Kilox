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
                || xOffset + nPoints > xPoints.length
                || yOffset + nPoints > yPoints.length) {
            throw new IndexOutOfBoundsException();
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
        if (xPoints == null || yPoints == null) {
            throw new NullPointerException();
        }
        if (nPoints < 0
                || xOffset < 0
                || yOffset < 0
                || xOffset + nPoints > xPoints.length
                || yOffset + nPoints > yPoints.length) {
            throw new IndexOutOfBoundsException();
        }
        if (nPoints < 3) {
            return;
        }
        int x0 = xPoints[xOffset];
        int y0 = yPoints[yOffset];
        for (int i = 1; i < nPoints - 1; i++) {
            nativeDrawTriangle(
                this.graphics,
                x0,
                y0,
                xPoints[xOffset + i],
                yPoints[yOffset + i],
                xPoints[xOffset + i + 1],
                yPoints[yOffset + i + 1],
                argbColor,
                true
            );
        }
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
        if (width == 0 || height == 0) {
            return;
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
                        int r = ((b >> 5) & 7) * 255 / 7;
                        int g = ((b >> 2) & 7) * 255 / 7;
                        int bl = (b & 3) * 255 / 3;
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
                    int byteIdx = bitPos >> 3;
                    int mask = 1 << (7 - (bitPos & 7));
                    int rgb = (pixels[byteIdx] & mask) != 0 ? 0x000000 : 0xffffff;
                    int a = (!hasAlpha || (transparencyMask[byteIdx] & mask) != 0) ? 0xff : 0x00;
                    argb[dstRow + col] = (a << 24) | rgb;
                }
            }
        } else {
            throw new IllegalArgumentException();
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
        if (width < 0 || height < 0) {
            throw new IllegalArgumentException();
        }
        if (width == 0 || height == 0) {
            return;
        }
        int[] argb = new int[width * height];
        nativeGetIntPixels(this.graphics, argb, 0, width, x, y, width, height, TYPE_INT_8888_ARGB);
        if (format == TYPE_BYTE_8_GRAY) {
            for (int row = 0; row < height; row++) {
                int dstRow = offset + row * scanlength;
                int srcRow = row * width;
                for (int col = 0; col < width; col++) {
                    int px = argb[srcRow + col];
                    int gray = (((px >> 16) & 0xff) + ((px >> 8) & 0xff) + (px & 0xff)) / 3;
                    pixels[dstRow + col] = (byte) gray;
                    if (transparencyMask != null) {
                        transparencyMask[dstRow + col] = (byte) ((px >>> 24) & 0xff);
                    }
                }
            }
        } else {
            throw new IllegalArgumentException();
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
