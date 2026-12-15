// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Clean-room Nokia UI 1.1–2.0 DirectUtils factory.
 */
public class DirectUtils {
    /** Nokia UI 1.2+ light font style constant (combinable with Font.STYLE_*). */
    public static final int STYLE_LIGHT = 64;

    private DirectUtils() {}

    public static DirectGraphics getDirectGraphics(Graphics g) {
        if (g == null) {
            throw new NullPointerException();
        }
        return new DirectGraphicsImpl(g);
    }

    public static Image createImage(byte[] imageData, int imageOffset, int imageLength) {
        return nativeCreateImageFromBytes(imageData, imageOffset, imageLength);
    }

    public static Image createImage(int width, int height, int argbColor) {
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException();
        }
        return nativeCreateImage(width, height, argbColor);
    }

    /**
     * Legacy Nokia UI 1.x font lookup by identifier.
     */
    public static Font getFont(int identifier) {
        if (identifier == Font.FONT_INPUT_TEXT) {
            return Font.getFont(Font.FONT_INPUT_TEXT);
        }
        return Font.getDefaultFont();
    }

    /**
     * Nokia UI 1.2+ free-sized font lookup matching face, style (including
     * {@link #STYLE_LIGHT}), and requested pixel height.
     */
    public static Font getFont(int face, int style, int height) {
        return nativeGetFont(face, style, height);
    }

    private static native Image nativeCreateImage(int width, int height, int argbColor);

    private static native Image nativeCreateImageFromBytes(
        byte[] imageData, int imageOffset, int imageLength
    );

    private static native Font nativeGetFont(int face, int style, int height);
}
