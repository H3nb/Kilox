// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.ui;

import java.io.IOException;

/**
 * Clean-room Siemens MIDP Image extension delegating to standard LCDUI Image.
 */
public class Image {
    protected Image() {
    }

    public static javax.microedition.lcdui.Image createImageWithoutScaling(String name)
            throws IOException {
        return javax.microedition.lcdui.Image.createImage(name);
    }

    public static javax.microedition.lcdui.Image createImageFromBitmap(
            byte[] imageData, int imageWidth, int imageHeight) {
        if (imageData == null || imageWidth <= 0 || imageHeight <= 0) {
            throw new IllegalArgumentException();
        }
        return javax.microedition.lcdui.Image.createImage(imageWidth, imageHeight);
    }

    public static javax.microedition.lcdui.Image createTransparentImageFromBitmap(
            byte[] imageData, int imageWidth, int imageHeight) {
        return createImageFromBitmap(imageData, imageWidth, imageHeight);
    }
}
