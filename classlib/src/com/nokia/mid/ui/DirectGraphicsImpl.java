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

    static void setGraphicsARGBColor(Graphics g, int argbColor) {
        nativeSetARGBColor(g, argbColor);
    }

    static int getGraphicsAlphaComponent(Graphics g) {
        return nativeGetAlphaComponent(g);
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
        nativeDrawPolygon(this.graphics, xPoints, xOffset, yPoints, yOffset, nPoints, argbColor);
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
        nativeDrawBytePixels(
            this.graphics,
            pixels,
            transparencyMask,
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
        nativeGetBytePixels(
            this.graphics,
            pixels,
            transparencyMask,
            offset,
            scanlength,
            x,
            y,
            width,
            height,
            format
        );
    }

    private static native void nativeSetARGBColor(Graphics g, int argb);

    private static native int nativeGetAlphaComponent(Graphics g);

    private static native void nativeDrawImage(
        Graphics g, Image img, int x, int y, int anchor, int manipulation
    );

    private static native void nativeDrawTriangle(
        Graphics g, int x1, int y1, int x2, int y2, int x3, int y3, int argb, boolean fill
    );

    private static native void nativeDrawPolygon(
        Graphics g, int[] xPoints, int xOffset, int[] yPoints, int yOffset, int nPoints, int argb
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

    private static native void nativeDrawBytePixels(
        Graphics g,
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

    private static native void nativeGetBytePixels(
        Graphics g,
        byte[] pixels,
        byte[] transparencyMask,
        int offset,
        int scanlength,
        int x,
        int y,
        int width,
        int height,
        int format
    );
}
