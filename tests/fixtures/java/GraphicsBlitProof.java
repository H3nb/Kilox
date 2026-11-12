// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public final class GraphicsBlitProof {
    private static Image source;
    private static Image image;
    private static Graphics graphics;
    private static int[] rgb;
    private static int[] results;

    public static void setup() {
        source = Image.createRGBImage(new int[] {0x80ff0000, 0x0000ff00, 0xff0000ff, 0xffffffff}, 2, 2, true);
        rgb = new int[] {0xff123456, 0x80ff0000, 0x0000ff00, 0xffabcdef};
    }

    public static void first(Graphics g) {
        g.setColor(0x0000ff);
        g.fillRect(0, 0, 5, 4);
        g.translate(1, 0);
        g.setClip(0, 0, 4, 4);
        g.drawImage(source, 0, 0, 0);
        g.drawRegion(source, 0, 0, 2, 1, 0, 4, 2, 40);
    }

    public static int second(Graphics g) {
        g.drawRGB(rgb, 2, -2, 0, 2, 2, 2, true);
        g.drawRGB(rgb, 1, 0, 2, 2, 2, 2, false);
        return g.getColor() == 0x0000ff && g.getTranslateX() == 1
            && g.getTranslateY() == 0 && g.getClipWidth() == 4
            && g.getClipHeight() == 4 ? 42 : -1;
    }

    private static int finish() {
        int value = second(graphics);
        graphics.copyArea(-1, 2, 4, 2, 0, 2, 0);
        return value;
    }

    public static int run() {
        setup();
        image = Image.createImage(5, 4);
        graphics = image.getGraphics();
        first(graphics);
        return finish();
    }

    public static int transforms() {
        source = Image.createRGBImage(new int[] {0xff000001, 0xff000002, 0xff000003, 0xff000004, 0xff000005, 0xff000006}, 2, 3, true);
        results = new int[72];
        for (int transform = 0; transform < 8; transform++) {
            image = Image.createImage(3, 3);
            graphics = image.getGraphics();
            graphics.drawRegion(source, 0, 0, 2, 3, transform, 0, 0, 0);
            image.getRGB(results, transform * 9, 3, 0, 0, 3, 3);
        }
        return 42;
    }

    public static int failures() {
        setup();
        image = Image.createImage(5, 4);
        graphics = image.getGraphics();
        graphics.setClip(0, 0, 0, 0);
        int count = 0;
        try { graphics.drawImage(null, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { graphics.drawRegion(null, 0, 0, 1, 1, 0, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { graphics.drawRGB(null, 0, 0, 0, 0, 0, 0, true); } catch (NullPointerException error) { count++; }
        try { graphics.drawImage(source, 0, 0, 5); } catch (IllegalArgumentException error) { count++; }
        try { graphics.drawRegion(source, 0, 0, 2, 2, 8, 0, 0, 0); } catch (IllegalArgumentException error) { count++; }
        try { graphics.drawRegion(source, -1, 0, 1, 1, 0, 0, 0, 0); } catch (IllegalArgumentException error) { count++; }
        try { graphics.drawRegion(image, 0, 0, 0, 0, 0, 0, 0, 0); } catch (IllegalArgumentException error) { count++; }
        try { graphics.copyArea(-1, 0, 1, 1, 0, 0, 0); } catch (IllegalArgumentException error) { count++; }
        try { graphics.copyArea(0, 0, 1, 1, 0, 0, 5); } catch (IllegalArgumentException error) { count++; }
        try { graphics.drawRGB(rgb, -1, 1, 0, 0, 1, 1, true); } catch (ArrayIndexOutOfBoundsException error) { count++; }
        try { graphics.drawRGB(rgb, 0, -2, 0, 0, 2, 2, true); } catch (ArrayIndexOutOfBoundsException error) { count++; }
        try { graphics.drawRegion(source, 0, 0, -1, 1, 0, 0, 0, 0); } catch (IllegalArgumentException error) { count++; }
        graphics.drawRegion(source, 0, 0, 0, 1, 0, 0, 0, 0);
        graphics.drawRGB(rgb, -2147483648, 2147483647, 0, 0, 0, 1, true);
        graphics.drawRGB(rgb, -2147483648, 2147483647, 0, 0, -1, 1, true);
        return count;
    }

    public static int nullReceivers() {
        setup();
        Graphics absent = null;
        int count = 0;
        try { absent.drawImage(source, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { absent.drawRegion(source, 0, 0, 1, 1, 0, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { absent.copyArea(0, 0, 0, 0, 0, 0, 0); } catch (NullPointerException error) { count++; }
        try { absent.drawRGB(null, 0, 0, 0, 0, 0, 0, false); } catch (NullPointerException error) { count++; }
        return count;
    }

    public static int selfImage() {
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        graphics.drawImage(image, 0, 0, 0);
        return 0;
    }

    public static int badBoolean() {
        setup();
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        graphics.drawRGB(rgb, 0, 2, 0, 0, 2, 2, false);
        return 42;
    }

    public static void expired(Graphics g, int key) {
        if (key == 1) g.drawImage(source, 0, 0, 0);
        else if (key == 2) g.drawRegion(source, 0, 0, 0, 0, 0, 0, 0, 0);
        else if (key == 3) g.copyArea(0, 0, 0, 0, 0, 0, 0);
        else g.drawRGB(null, 0, 0, 0, 0, 0, 0, false);
    }
}
