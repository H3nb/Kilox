// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

import javax.microedition.lcdui.Image;

/** Clean-room JSR-184 M3G 1.1 Image2D texture / background image container. */
public class Image2D extends Object3D {
    public static final int ALPHA = 96;
    public static final int LUMINANCE = 97;
    public static final int LUMINANCE_ALPHA = 98;
    public static final int RGB = 99;
    public static final int RGBA = 100;

    private static int nextTexId = 1;

    final int texId;
    int version = 1;
    final int format;
    final int width;
    final int height;
    final boolean mutable;
    final byte[] pixels;

    public Image2D(int format, Object image) {
        if (image == null) {
            throw new NullPointerException();
        }
        int bpp = bytesPerPixel(format);
        if (!(image instanceof Image)) {
            throw new IllegalArgumentException();
        }
        Image lcdui = (Image) image;
        int w = lcdui.getWidth();
        int h = lcdui.getHeight();
        int[] argb = new int[w * h];
        lcdui.getRGB(argb, 0, w, 0, 0, w, h);

        this.texId = allocTexId();
        this.format = format;
        this.width = w;
        this.height = h;
        this.mutable = false;
        this.pixels = new byte[w * h * bpp];
        convertArgbToFormat(argb, format, this.pixels);
    }

    public Image2D(int format, int width, int height) {
        int bpp = bytesPerPixel(format);
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException();
        }
        this.texId = allocTexId();
        this.format = format;
        this.width = width;
        this.height = height;
        this.mutable = true;
        this.pixels = new byte[width * height * bpp];
    }

    public Image2D(int format, int width, int height, byte[] image) {
        int bpp = bytesPerPixel(format);
        if (image == null) {
            throw new NullPointerException();
        }
        if (width <= 0 || height <= 0 || image.length < width * height * bpp) {
            throw new IllegalArgumentException();
        }
        this.texId = allocTexId();
        this.format = format;
        this.width = width;
        this.height = height;
        this.mutable = false;
        this.pixels = new byte[width * height * bpp];
        System.arraycopy(image, 0, this.pixels, 0, this.pixels.length);
    }

    public Image2D(int format, int width, int height, byte[] image, byte[] palette) {
        int bpp = bytesPerPixel(format);
        if (image == null || palette == null) {
            throw new NullPointerException();
        }
        if (width <= 0 || height <= 0 || image.length < width * height) {
            throw new IllegalArgumentException();
        }
        if (palette.length < bpp || (palette.length % bpp) != 0) {
            throw new IllegalArgumentException();
        }
        int entries = palette.length / bpp;
        this.texId = allocTexId();
        this.format = format;
        this.width = width;
        this.height = height;
        this.mutable = false;
        int count = width * height;
        byte[] dst = new byte[count * bpp];
        this.pixels = dst;
        if (bpp == 3) {
            int dstOff = 0;
            for (int i = 0; i < count; i++) {
                int idx = image[i] & 0xff;
                if (idx >= entries) {
                    idx = 0;
                }
                int srcOff = idx * 3;
                dst[dstOff] = palette[srcOff];
                dst[dstOff + 1] = palette[srcOff + 1];
                dst[dstOff + 2] = palette[srcOff + 2];
                dstOff += 3;
            }
        } else if (bpp == 4) {
            int dstOff = 0;
            for (int i = 0; i < count; i++) {
                int idx = image[i] & 0xff;
                if (idx >= entries) {
                    idx = 0;
                }
                int srcOff = idx << 2;
                dst[dstOff] = palette[srcOff];
                dst[dstOff + 1] = palette[srcOff + 1];
                dst[dstOff + 2] = palette[srcOff + 2];
                dst[dstOff + 3] = palette[srcOff + 3];
                dstOff += 4;
            }
        } else {
            int dstOff = 0;
            for (int i = 0; i < count; i++) {
                int idx = image[i] & 0xff;
                if (idx >= entries) {
                    idx = 0;
                }
                int srcOff = idx * bpp;
                for (int c = 0; c < bpp; c++) {
                    dst[dstOff + c] = palette[srcOff + c];
                }
                dstOff += bpp;
            }
        }
    }

    private Image2D(int format, int width, int height, boolean mutable, byte[] src) {
        this.texId = allocTexId();
        this.format = format;
        this.width = width;
        this.height = height;
        this.mutable = mutable;
        this.pixels = new byte[src.length];
        System.arraycopy(src, 0, this.pixels, 0, src.length);
    }

    private static synchronized int allocTexId() {
        return nextTexId++;
    }

    Object3D duplicateImpl() {
        return new Image2D(format, width, height, mutable, pixels);
    }

    public void set(int x, int y, int width, int height, byte[] image) {
        if (image == null) {
            throw new NullPointerException();
        }
        if (!mutable) {
            throw new IllegalStateException();
        }
        int bpp = bytesPerPixel(format);
        if (x < 0 || y < 0 || width <= 0 || height <= 0
            || x + width > this.width || y + height > this.height
            || image.length < width * height * bpp) {
            throw new IllegalArgumentException();
        }
        int rowBytes = width * bpp;
        for (int row = 0; row < height; row++) {
            int dstOff = ((y + row) * this.width + x) * bpp;
            System.arraycopy(image, row * rowBytes, this.pixels, dstOff, rowBytes);
        }
        this.version++;
    }

    public boolean isMutable() {
        return mutable;
    }

    public int getFormat() {
        return format;
    }

    public int getWidth() {
        return width;
    }

    public int getHeight() {
        return height;
    }

    static int bytesPerPixel(int format) {
        switch (format) {
            case ALPHA:
            case LUMINANCE:
                return 1;
            case LUMINANCE_ALPHA:
                return 2;
            case RGB:
                return 3;
            case RGBA:
                return 4;
            default:
                throw new IllegalArgumentException();
        }
    }

    private static void convertArgbToFormat(int[] argb, int format, byte[] out) {
        int o = 0;
        for (int i = 0; i < argb.length; i++) {
            int px = argb[i];
            int a = (px >>> 24) & 0xff;
            int r = (px >>> 16) & 0xff;
            int g = (px >>> 8) & 0xff;
            int b = px & 0xff;
            switch (format) {
                case ALPHA:
                    out[o++] = (byte) a;
                    break;
                case LUMINANCE:
                    out[o++] = (byte) ((r * 77 + g * 150 + b * 29) >>> 8);
                    break;
                case LUMINANCE_ALPHA:
                    out[o++] = (byte) ((r * 77 + g * 150 + b * 29) >>> 8);
                    out[o++] = (byte) a;
                    break;
                case RGB:
                    out[o++] = (byte) r;
                    out[o++] = (byte) g;
                    out[o++] = (byte) b;
                    break;
                case RGBA:
                    out[o++] = (byte) r;
                    out[o++] = (byte) g;
                    out[o++] = (byte) b;
                    out[o++] = (byte) a;
                    break;
                default:
                    throw new IllegalArgumentException();
            }
        }
    }
}
