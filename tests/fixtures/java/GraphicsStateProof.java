// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public final class GraphicsStateProof {
    private static Image image;
    private static Graphics first;
    private static Graphics second;

    private static int badRgb(Graphics g, int r, int green, int b) {
        try { g.setColor(r, green, b); return 0;
        } catch (IllegalArgumentException error) { return 1; }
    }

    private static int badGray(Graphics g, int value) {
        try { g.setGrayScale(value); return 0;
        } catch (IllegalArgumentException error) { return 1; }
    }

    public static int inspect(Graphics g) {
        if (g.getColor() != 0 || g.getTranslateX() != 0 || g.getTranslateY() != 0
            || g.getClipX() != 0 || g.getClipY() != 0
            || g.getClipWidth() != 4 || g.getClipHeight() != 3) return -1;
        g.setColor(0x80123456);
        if (g.getColor() != 0x123456 || g.getRedComponent() != 18
            || g.getGreenComponent() != 52 || g.getBlueComponent() != 86) return -2;
        g.setColor(10, 20, 30);
        if (badRgb(g, -1, 20, 30) != 1 || badRgb(g, 10, 256, 30) != 1
            || badRgb(g, 10, 20, -1) != 1 || g.getColor() != 0x0a141e) return -3;
        g.setGrayScale(77);
        if (badGray(g, -1) != 1 || badGray(g, 256) != 1
            || g.getColor() != 0x4d4d4d || g.getRedComponent() != 77
            || g.getGreenComponent() != 77 || g.getBlueComponent() != 77) return -4;
        g.setGrayScale(0);
        if (g.getColor() != 0) return -5;
        g.setGrayScale(255);
        if (g.getColor() != 0xffffff) return -6;
        g.setColor(10, 20, 30);
        g.translate(1, -1);
        if (g.getTranslateX() != 1 || g.getTranslateY() != -1
            || g.getClipX() != -1 || g.getClipY() != 1
            || g.getClipWidth() != 4 || g.getClipHeight() != 3) return -7;
        g.setClip(-1, 1, 3, 2);
        g.translate(-1, 1);
        g.clipRect(1, 0, 3, 3);
        int x = g.getClipX(), y = g.getClipY();
        int width = g.getClipWidth(), height = g.getClipHeight();
        if (x != 1 || y != 0 || width != 2 || height != 2) return -8;
        g.setClip(-100, -100, 500, 500);
        g.setClip(x, y, width, height);
        if (g.getStrokeStyle() != Graphics.SOLID) return -12;
        g.setStrokeStyle(Graphics.DOTTED);
        try {
            g.setStrokeStyle(2);
            return -13;
        } catch (IllegalArgumentException error) {
            if (g.getStrokeStyle() != Graphics.DOTTED) return -14;
        }
        return 42;
    }

    public static int finishGraphics(Graphics g) {
        if (g.getColor() != 0x0a141e || g.getTranslateX() != 0 || g.getTranslateY() != 0
            || g.getClipX() != 1 || g.getClipY() != 0
            || g.getClipWidth() != 2 || g.getClipHeight() != 2
            || g.getStrokeStyle() != Graphics.DOTTED) return -9;
        g.fillRect(0, 0, 4, 3);
        g.clipRect(0, 0, -1, 4);
        if (g.getClipWidth() != 0) return -10;
        g.setColor(0xff0000);
        g.fillRect(0, 0, 4, 3);
        return 42;
    }

    private static int finish() {
        if (second.getColor() != 0 || second.getTranslateX() != 0
            || second.getTranslateY() != 0 || second.getClipX() != 0
            || second.getClipY() != 0 || second.getClipWidth() != 4
            || second.getClipHeight() != 3 || second.getStrokeStyle() != Graphics.SOLID) return -11;
        int result = finishGraphics(first);
        second.setGrayScale(77);
        second.fillRect(3, 2, 1, 1);
        return result;
    }

    public static int run() {
        image = Image.createImage(4, 3);
        first = image.getGraphics();
        second = image.getGraphics();
        int result = inspect(first);
        return result == 42 ? finish() : result;
    }

    public static int nullFailures() {
        Graphics absent = null;
        int count = 0;
        try { absent.getColor(); } catch (NullPointerException error) { count++; }
        try { absent.setColor(-1, 0, 0); } catch (NullPointerException error) { count++; }
        try { absent.clipRect(0, 0, 1, 1); } catch (NullPointerException error) { count++; }
        return count;
    }

    public static int strokeOutline() {
        image = Image.createImage(9, 6);
        Graphics g = image.getGraphics();
        g.setClip(1, 0, 7, 6);
        g.setStrokeStyle(Graphics.DOTTED);
        g.drawLine(0, 0, 8, 0);
        g.setStrokeStyle(Graphics.SOLID);
        g.drawRoundRect(1, 1, 6, 4, 4, 4);
        return g.getStrokeStyle() == Graphics.SOLID ? 42 : -1;
    }

    public static int unsupportedGray() {
        return Image.createImage(1, 1).getGraphics().getGrayScale();
    }
}
