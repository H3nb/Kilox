// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public final class GraphicsDrawingProof {
    private static Image image;
    private static Graphics graphics;

    public static void first(Graphics g) {
        g.setColor(0xffffff);
        g.fillRect(0, 0, 7, 6);
        g.setColor(0x112233);
        g.translate(1, 1);
        g.setClip(0, 0, 5, 4);
        g.drawLine(-2, -1, 5, 3);
        g.drawLine(5, 3, -2, -1);
        g.setColor(0x445566);
        g.drawRect(0, 0, 3, 2);
        g.drawRect(1, 1, -1, 2);
        g.drawRect(4, 0, 0, 0);
        g.setColor(0x667788);
        g.fillRoundRect(-1, 0, 6, 5, 4, 4);
        g.fillRoundRect(0, 0, 0, 2, 4, 4);
        g.setColor(0x445566);
    }

    public static int second(Graphics g) {
        if (g.getColor() != 0x445566 || g.getTranslateX() != 1 || g.getTranslateY() != 1
            || g.getClipX() != 0 || g.getClipY() != 0
            || g.getClipWidth() != 5 || g.getClipHeight() != 4) return -1;
        g.setColor(0x778899);
        g.fillTriangle(0, 0, 4, 1, 1, 3);
        g.fillTriangle(4, 3, 4, 3, 4, 3);
        g.setColor(0xaabbcc);
        g.drawLine(2147483647, 2147483647, -2147483648, -2147483648);
        return g.getColor() == 0xaabbcc && g.getClipWidth() == 5 ? 42 : -2;
    }

    private static int finish() { return second(graphics); }

    public static int run() {
        image = Image.createImage(7, 6);
        graphics = image.getGraphics();
        first(graphics);
        return finish();
    }

    public static int extremeTriangle() {
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        graphics.setColor(0x123456);
        graphics.fillTriangle(-2147483648, -2147483648, 2147483647, -2147483648, 0, 2147483647);
        return 42;
    }

    public static int roundedNormalization() {
        image = Image.createImage(7, 4);
        graphics = image.getGraphics();
        graphics.setColor(0xffffff);
        graphics.fillRect(0, 0, 7, 4);
        graphics.setColor(0x123456);
        graphics.fillRoundRect(0, 0, 3, 4, -2, 2);
        graphics.setColor(0xabcdef);
        graphics.fillRoundRect(3, 0, 4, 4, 99, 99);
        graphics.fillRoundRect(0, 0, 0, 4, 99, 99);
        graphics.fillRoundRect(0, 0, 7, -1, 99, 99);
        return 42;
    }

    public static int nullFailures() {
        Graphics absent = null;
        int count = 0;
        try { absent.drawLine(0, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { absent.drawRect(0, 0, -1, 0); } catch (NullPointerException error) { count++; }
        try { absent.fillTriangle(0, 0, 0, 0, 0, 0); } catch (NullPointerException error) { count++; }
        return count;
    }
}
