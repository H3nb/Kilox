// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Graphics;
public final class LcduiImageProof {
    private static Image mutable;
    private static Image immutable;
    private static Image alias;
    private static Graphics first;
    private static Graphics second;
    private static int[] source;
    private static int[] readback;
    private static int[] errors;

    public static int immutableRgb() {
        source = new int[] {0x00112233, 0x80123456, 0xff123456, 0x00abcdef};
        immutable = Image.createRGBImage(source, 2, 2, true);
        source[0] = 0;
        readback = new int[4];
        immutable.getRGB(readback, 2, -2, 0, 0, 2, 2);
        return immutable.isMutable() ? -1 : immutable.getWidth() * immutable.getHeight();
    }

    public static int opaqueRgb() {
        source = new int[] {0x00112233, 0x80123456};
        immutable = Image.createRGBImage(source, 2, 1, false);
        readback = new int[2];
        immutable.getRGB(readback, 0, 2, 0, 0, 2, 1);
        return readback.length;
    }

    private static int draw() {
        first.fillRect(-1, -1, 4, 3);
        second.fillRect(3, 2, 1, 1);
        mutable.getRGB(readback, 0, 4, 0, 0, 4, 3);
        return mutable.getWidth() * mutable.getHeight();
    }

    public static int mutableTarget() {
        mutable = Image.createImage(4, 3);
        alias = mutable;
        first = mutable.getGraphics();
        first.setColor(0xff0000);
        first.translate(1, 1);
        first.setClip(0, 0, 2, 1);
        second = mutable.getGraphics();
        readback = new int[12];
        return draw();
    }

    private static int caughtState() { return 4; }
    public static int immutableGraphics() {
        immutable = Image.createRGBImage(new int[] {0}, 1, 1, true);
        try {
            first = immutable.getGraphics();
            return 0;
        } catch (IllegalStateException error) {
            return caughtState();
        }
    }

    private static int badRead(Image image, int[] data, int offset, int stride, int x, int y, int width, int height) {
        try {
            image.getRGB(data, offset, stride, x, y, width, height);
            return 0;
        } catch (NullPointerException error) { return 1;
        } catch (ArrayIndexOutOfBoundsException error) { return 2;
        } catch (IllegalArgumentException error) { return 3; }
    }

    private static int badCreate(int[] data, int width, int height) {
        try { immutable = Image.createRGBImage(data, width, height, true); return 0;
        } catch (NullPointerException error) { return 1;
        } catch (ArrayIndexOutOfBoundsException error) { return 2;
        } catch (IllegalArgumentException error) { return 3; }
    }

    public static int failures() {
        mutable = Image.createImage(2, 2);
        readback = new int[] {9, 8};
        errors = new int[13];
        errors[0] = badRead(null, readback, 0, 2, 0, 0, 2, 1);
        errors[1] = badRead(mutable, null, 0, 2, 0, 0, 2, 1);
        errors[2] = badRead(mutable, readback, 0, 1, 0, 0, 2, 1);
        errors[3] = badRead(mutable, readback, 0, 1, -1, 0, 1, 1);
        errors[4] = badRead(mutable, readback, -1, 1, 0, 0, 1, 1);
        errors[5] = badRead(mutable, readback, 1, 2, 0, 0, 2, 1);
        errors[6] = badRead(mutable, readback, 2147483647, 0, 3, 0, -1, 1);
        errors[7] = badRead(mutable, readback, -2147483648, -2147483648, 0, 0, 0, 1);
        errors[8] = badRead(mutable, readback, 2147483647, 2, 0, 0, 2, 0);
        errors[9] = badCreate(null, 1, 1);
        errors[10] = badCreate(readback, 0, 1);
        errors[11] = badCreate(readback, 2, 2);
        try { Image.createImage(0, 1); errors[12] = 0;
        } catch (IllegalArgumentException error) { errors[12] = 3; }
        return errors.length;
    }

    private static int finishBig() {
        immutable.getRGB(source, 0, 1024, 0, 0, 1024, 1024);
        return source[0];
    }
    public static int maximumState() {
        source = new int[1024 * 1024];
        source[0] = 0xff123456;
        immutable = Image.createRGBImage(source, 1024, 1024, false);
        return finishBig();
    }

    public static int imageLimit() {
        mutable = Image.createImage(1024, 1024);
        immutable = Image.createImage(1, 1);
        return 0;
    }
    public static int translationLimit() {
        mutable = Image.createImage(2, 2);
        first = mutable.getGraphics();
        first.translate(2147483647, 0);
        first.translate(1, 1);
        return 0;
    }
}
