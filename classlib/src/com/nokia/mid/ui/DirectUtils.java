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
        Image decoded = Image.createImage(imageData, imageOffset, imageLength);
        int width = decoded.getWidth();
        int height = decoded.getHeight();
        Image mutable = nativeCreateImage(width, height, 0);
        int[] argb = new int[width * height];
        decoded.getRGB(argb, 0, width, 0, 0, width, height);
        getDirectGraphics(mutable.getGraphics()).drawPixels(
            argb,
            true,
            0,
            width,
            0,
            0,
            width,
            height,
            0,
            DirectGraphics.TYPE_INT_8888_ARGB
        );
        return mutable;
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
     * Nokia UI 1.2+ font lookup matching face, style (including {@link #STYLE_LIGHT}),
     * and requested pixel height to the closest supported logical strike.
     */
    public static Font getFont(int face, int style, int height) {
        if (height < 0) {
            throw new IllegalArgumentException();
        }
        if (face != Font.FACE_SYSTEM
                && face != Font.FACE_MONOSPACE
                && face != Font.FACE_PROPORTIONAL) {
            throw new IllegalArgumentException();
        }
        int allowedStyleMask = Font.STYLE_BOLD | Font.STYLE_ITALIC | Font.STYLE_UNDERLINED | STYLE_LIGHT;
        if ((style & ~allowedStyleMask) != 0) {
            throw new IllegalArgumentException();
        }
        int lcduiStyle = style & (Font.STYLE_BOLD | Font.STYLE_ITALIC | Font.STYLE_UNDERLINED);
        int size;
        if (height == 0) {
            size = Font.SIZE_MEDIUM;
        } else if (height <= 14) {
            size = Font.SIZE_SMALL;
        } else if (height <= 20) {
            size = Font.SIZE_MEDIUM;
        } else {
            size = Font.SIZE_LARGE;
        }
        return Font.getFont(face, lcduiStyle, size);
    }

    private static native Image nativeCreateImage(int width, int height, int argbColor);
}
