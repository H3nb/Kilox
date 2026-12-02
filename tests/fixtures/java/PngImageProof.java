// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Graphics;

public final class PngImageProof {
    public static Image image;
    public static Image alias;
    public static Image target;
    public static byte[] source;
    public static int[] pixels;
    public static int[] errors;

    public static Image decode(byte[] data, int offset, int length) {
        return Image.createImage(data, offset, length);
    }

    private static int finish() {
        pixels = new int[5];
        image.getRGB(pixels, 0, 5, 0, 0, 5, 1);
        return end(image.isMutable() ? -1 : image.getWidth() * image.getHeight());
    }

    private static int end(int result) { return result; }

    public static int whole() {
        source = PngFixtureData.alpha();
        image = decode(source, 0, source.length);
        alias = image;
        source[0] = 0;
        return finish();
    }

    private static int range(int suffix, boolean includeSuffix) {
        byte[] original = PngFixtureData.alpha();
        source = new byte[original.length + 2 + suffix];
        source[0] = 12;
        source[1] = 34;
        for (int i = 0; i < original.length; i++) source[i + 2] = original[i];
        int length = original.length + (includeSuffix ? suffix : 0);
        image = decode(source, 2, length);
        alias = image;
        return finish();
    }

    public static int exactEnd() { return range(0, false); }
    public static int padded() { return range(3, false); }
    public static int packed() { return range(3, true); }

    private static int fault(byte[] data, int offset, int length) {
        try { image = decode(data, offset, length); return 0; }
        catch (NullPointerException e) { return 1; }
        catch (ArrayIndexOutOfBoundsException e) { return 2; }
        catch (IllegalArgumentException e) { return 3; }
    }

    public static int errors() {
        source = PngFixtureData.alpha();
        image = decode(source, 0, source.length);
        alias = image;
        errors = new int[12];
        errors[0] = fault(null, -1, -1);
        errors[1] = fault(source, -1, source.length);
        errors[2] = fault(source, 0, 0);
        errors[3] = fault(source, 0, -1);
        errors[4] = fault(source, source.length, 1);
        errors[5] = fault(source, 1, source.length);
        errors[6] = fault(source, 2147483647, 1);
        errors[7] = fault(source, 1, 2147483647);
        errors[8] = fault(new byte[0], 0, 1);
        errors[9] = fault(new byte[] {1, 2, 3}, 0, 3);
        source[50] = (byte)(source[50] ^ 1);
        errors[10] = fault(source, 0, source.length);
        byte[] trailing = new byte[source.length + 1];
        for (int i = 0; i < source.length; i++) trailing[i] = source[i];
        trailing[50] = (byte)(trailing[50] ^ 1);
        // The packed image has a bad IEND CRC even though the IDAT bytes are valid.
        trailing[source.length - 1] = (byte)(trailing[source.length - 1] ^ 1);
        errors[11] = fault(trailing, 0, trailing.length);
        return image == alias ? finish() : -2;
    }

    public static int composite() {
        whole();
        target = Image.createImage(5, 1);
        Graphics graphics = target.getGraphics();
        graphics.setColor(255);
        graphics.fillRect(0, 0, 5, 1);
        graphics.drawImage(image, 0, 0, 0);
        target.getRGB(pixels, 0, 5, 0, 0, 5, 1);
        try { image.getGraphics(); return -1; }
        catch (IllegalStateException e) { return 4; }
    }

    public static int pressure() {
        for (int i = 0; i < 4; i++) {
            image = Image.createImage(PngFixtureData.pressure(), 0, PngFixtureData.pressureLength());
        }
        alias = image;
        return image.getWidth() + image.getHeight();
    }

    public static int liveLimit() {
        image = Image.createImage(PngFixtureData.pressure(), 0, PngFixtureData.pressureLength());
        alias = image;
        target = Image.createImage(PngFixtureData.pressure(), 0, PngFixtureData.pressureLength());
        return Image.createImage(PngFixtureData.alpha(), 0, PngFixtureData.alphaLength()).getWidth();
    }

    public static int headerLimit() {
        source = PngFixtureData.oversized();
        image = Image.createImage(source, 0, source.length);
        return 0;
    }
}
