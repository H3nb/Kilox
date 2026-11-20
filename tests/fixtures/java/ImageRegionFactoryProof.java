// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public final class ImageRegionFactoryProof {
    public static Image source;
    public static Image mutableSource;
    public static Image copy;
    public static int[] results;
    public static int[] snapshot;

    public static int transforms() {
        source = Image.createRGBImage(new int[] {
            0xff999999, 0xff888888, 0xff777777, 0xff666666, 0xff555555,
            0xff444444, 0x00112233, 0x40123456, 0x8013579b, 0xff333333,
            0xff222222, 0xff2468ac, 0xc03579bd, 0x7fabcdef, 0xff111111,
            0xff010101, 0xff020202, 0xff030303, 0xff040404, 0xff050505
        }, 5, 4, true);
        results = new int[64];
        for (int transform = 0; transform < 8; transform++) {
            copy = Image.createImage(source, 1, 1, 3, 2, transform);
            int width = copy.getWidth();
            int height = copy.getHeight();
            int offset = transform * 8;
            results[offset] = width;
            results[offset + 1] = height;
            copy.getRGB(results, offset + 2, width, 0, 0, width, height);
        }
        return 42;
    }

    public static int snapshotMutableSource() {
        mutableSource = Image.createImage(2, 2);
        Graphics graphics = mutableSource.getGraphics();
        graphics.setColor(0x00112233);
        graphics.fillRect(0, 0, 2, 2);
        copy = Image.createImage(mutableSource, 0, 0, 2, 2, 5);
        graphics.setColor(0x00445566);
        graphics.fillRect(0, 0, 2, 2);
        snapshot = new int[4];
        copy.getRGB(snapshot, 0, 2, 0, 0, 2, 2);
        return copy.isMutable() ? -1 : 42;
    }

    public static int invalidArguments() {
        source = Image.createRGBImage(new int[] {0xff010203}, 1, 1, true);
        copy = source;
        int failures = 0;
        try { Image.createImage(null, 0, 0, 1, 1, 0); }
        catch (NullPointerException error) { failures++; }
        try { Image.createImage(source, 0, 0, 0, 1, 0); }
        catch (IllegalArgumentException error) { failures++; }
        try { Image.createImage(source, 0, 0, 1, -1, 0); }
        catch (IllegalArgumentException error) { failures++; }
        try { Image.createImage(source, -1, 0, 1, 1, 0); }
        catch (IllegalArgumentException error) { failures++; }
        try { Image.createImage(source, 2147483647, 0, 2147483647, 1, 0); }
        catch (IllegalArgumentException error) { failures++; }
        try { Image.createImage(source, 0, 0, 1, 1, -1); }
        catch (IllegalArgumentException error) { failures++; }
        return failures;
    }

    public static int allocationPressure() {
        int[] pixels = new int[512 * 512];
        pixels[0] = 0x80445566;
        pixels[pixels.length - 1] = 0xff112233;
        source = Image.createRGBImage(pixels, 512, 512, true);
        pixels = null;
        for (int index = 0; index < 3; index++) {
            copy = Image.createImage(source, 0, 0, 512, 512, 0);
            copy = null;
        }
        copy = Image.createImage(source, 0, 0, 512, 512, 2);
        return copy.isMutable() ? -1 : copy.getWidth();
    }
}
