// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Clean-room Nokia UI 1.1 DirectUtils factory.
 */
public class DirectUtils {
    private DirectUtils() {}

    public static DirectGraphics getDirectGraphics(Graphics g) {
        if (g == null) {
            throw new NullPointerException();
        }
        return new DirectGraphicsImpl(g);
    }

    public static Image createImage(byte[] imageData, int imageOffset, int imageLength) {
        return Image.createImage(imageData, imageOffset, imageLength);
    }

    public static Image createImage(int width, int height, int argbColor) {
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException();
        }
        return nativeCreateImage(width, height, argbColor);
    }

    private static native Image nativeCreateImage(int width, int height, int argbColor);
}
