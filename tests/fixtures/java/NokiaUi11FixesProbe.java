// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.DirectGraphics;
import com.nokia.mid.ui.DirectUtils;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi11FixesProbe extends MIDlet {
    public static int drawPolygonOk;
    public static int copyAreaAlphaOk;
    public static int fullCanvasModeOk;
    public static int createImageBytesOk;
    public static int bytePixelsOk;

    // Minimal 1x1 red PNG wrapped in padding bytes to verify offset/length handling.
    private static final byte[] PADDED_RED_PNG = new byte[] {
        0x11, 0x22,
        (byte) 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x02, 0x00, 0x00, 0x00, (byte) 0x90, 0x77, 0x53, (byte) 0xDE,
        0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54,
        0x08, (byte) 0xD7, 0x63, (byte) 0xF8, (byte) 0xCF, (byte) 0xC0, 0x00, 0x00,
        0x03, 0x01, 0x01, 0x00, 0x18, (byte) 0xDD, (byte) 0x8D, (byte) 0xB0,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        (byte) 0xAE, 0x42, 0x60, (byte) 0x82,
        0x33
    };

    private NokiaUi11FullCanvas canvas;

    protected void startApp() {
        this.canvas = new NokiaUi11FullCanvas();
        Display.getDisplay(this).setCurrent(this.canvas);

        drawPolygonOk = testDrawPolygon() ? 42 : 0;
        copyAreaAlphaOk = testCopyAreaAlpha() ? 42 : 0;
        fullCanvasModeOk = testFullCanvasMode(this.canvas) ? 42 : 0;
        createImageBytesOk = testCreateImageFromBytes() ? 42 : 0;
        bytePixelsOk = testBytePixels() ? 42 : 0;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    private static boolean testDrawPolygon() {
        Image img = DirectUtils.createImage(5, 5, 0xFF000000);
        DirectGraphics dg = DirectUtils.getDirectGraphics(img.getGraphics());
        int[] xs = new int[] { 1, 3, 3, 1 };
        int[] ys = new int[] { 1, 1, 3, 3 };
        dg.drawPolygon(xs, 0, ys, 0, 4, 0x80FFFFFF);
        int[] rgb = new int[25];
        img.getRGB(rgb, 0, 5, 0, 0, 5, 5);
        // Corners and edges must be blended exactly once (0xFF808080), center untouched.
        if (rgb[1 * 5 + 1] != 0xFF808080
                || rgb[1 * 5 + 2] != 0xFF808080
                || rgb[1 * 5 + 3] != 0xFF808080
                || rgb[2 * 5 + 2] != 0xFF000000
                || rgb[3 * 5 + 3] != 0xFF808080) {
            return false;
        }
        // 2-point segment must also blend once.
        Image seg = DirectUtils.createImage(4, 1, 0xFF000000);
        DirectGraphics sdg = DirectUtils.getDirectGraphics(seg.getGraphics());
        sdg.drawPolygon(new int[] { 1, 2 }, 0, new int[] { 0, 0 }, 0, 2, 0x80FFFFFF);
        int[] segRgb = new int[4];
        seg.getRGB(segRgb, 0, 4, 0, 0, 4, 1);
        if (segRgb[1] != 0xFF808080 || segRgb[2] != 0xFF808080) {
            return false;
        }
        // Null and out-of-bounds checks must throw the expected guest exceptions.
        boolean npe = false;
        try {
            dg.drawPolygon(null, 0, ys, 0, 4, 0xFFFFFFFF);
        } catch (NullPointerException expected) {
            npe = true;
        }
        boolean oob = false;
        try {
            dg.drawPolygon(xs, 2, ys, 0, 3, 0xFFFFFFFF);
        } catch (ArrayIndexOutOfBoundsException expected) {
            oob = true;
        }
        return npe && oob;
    }

    private static boolean testCopyAreaAlpha() {
        Image img = DirectUtils.createImage(3, 2, 0x00123456);
        Graphics g = img.getGraphics();
        DirectGraphics dg = DirectUtils.getDirectGraphics(g);
        g.setColor(0x0000FF00);
        g.fillRect(0, 0, 1, 1);
        dg.setARGBColor(0x80FF0000);
        g.fillRect(1, 0, 1, 1);
        g.copyArea(0, 0, 2, 1, 1, 0, Graphics.TOP | Graphics.LEFT);
        g.copyArea(2, 1, 1, 1, 0, 0, Graphics.TOP | Graphics.LEFT);
        int[] rgb = new int[6];
        img.getRGB(rgb, 0, 3, 0, 0, 3, 2);
        return rgb[0] == 0x00123456
            && rgb[1] == 0xFF00FF00
            && rgb[2] == 0x80FF0000;
    }

    private static boolean testFullCanvasMode(NokiaUi11FullCanvas fc) {
        int initialHeight = fc.getHeight();
        fc.setFullScreenMode(false);
        return initialHeight == 320 && fc.getHeight() == 320;
    }

    private static boolean testCreateImageFromBytes() {
        Image img = DirectUtils.createImage(PADDED_RED_PNG, 2, PADDED_RED_PNG.length - 3);
        if (!img.isMutable() || img.getWidth() != 1 || img.getHeight() != 1) {
            return false;
        }
        int[] px = new int[1];
        img.getRGB(px, 0, 1, 0, 0, 1, 1);
        if (px[0] != 0xFFFF0000) {
            return false;
        }
        // Mutating the decoded image must succeed.
        Graphics g = img.getGraphics();
        g.setColor(0x0000FF00);
        g.fillRect(0, 0, 1, 1);
        img.getRGB(px, 0, 1, 0, 0, 1, 1);
        if (px[0] != 0xFF00FF00) {
            return false;
        }
        boolean npe = false;
        try {
            DirectUtils.createImage(null, 0, 1);
        } catch (NullPointerException expected) {
            npe = true;
        }
        boolean oob = false;
        try {
            DirectUtils.createImage(PADDED_RED_PNG, 2, PADDED_RED_PNG.length);
        } catch (ArrayIndexOutOfBoundsException expected) {
            oob = true;
        }
        boolean bad = false;
        try {
            DirectUtils.createImage(PADDED_RED_PNG, 0, 4);
        } catch (IllegalArgumentException expected) {
            bad = true;
        }
        return npe && oob && bad;
    }

    private static boolean testBytePixels() {
        Image img = DirectUtils.createImage(4, 1, 0xFF112233);
        DirectGraphics dg = DirectUtils.getDirectGraphics(img.getGraphics());
        // Atomic out-of-bounds drawPixels(byte[]) must leave destination unchanged.
        boolean oob = false;
        try {
            dg.drawPixels(
                new byte[] { (byte) 0xFF },
                new byte[0],
                0,
                4,
                0,
                0,
                4,
                1,
                0,
                DirectGraphics.TYPE_BYTE_4_GRAY
            );
        } catch (ArrayIndexOutOfBoundsException expected) {
            oob = true;
        }
        int[] rgb = new int[4];
        img.getRGB(rgb, 0, 4, 0, 0, 4, 1);
        if (!oob || rgb[0] != 0xFF112233) {
            return false;
        }
        // TYPE_BYTE_4_GRAY draw + get round-trip with aliased mask test.
        byte[] src4 = new byte[] { (byte) 0x0F, (byte) 0x84 };
        dg.drawPixels(src4, null, 0, 4, 0, 0, 4, 1, 0, DirectGraphics.TYPE_BYTE_4_GRAY);
        byte[] out4 = new byte[2];
        dg.getPixels(out4, null, 0, 4, 0, 0, 4, 1, DirectGraphics.TYPE_BYTE_4_GRAY);
        if (out4[0] != src4[0] || out4[1] != src4[1]) {
            return false;
        }
        byte[] aliased = new byte[2];
        dg.getPixels(aliased, aliased, 0, 4, 0, 0, 4, 1, DirectGraphics.TYPE_BYTE_4_GRAY);
        return (aliased[0] & 0xFF) == 0xFF && (aliased[1] & 0xFF) == 0xFF;
    }
}
