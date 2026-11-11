// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Graphics;

public final class ArithmeticMidletProof extends MIDlet {
    private Image image;
    private Graphics graphics;
    private int[] pixels;
    private int[] copied;
    private ArithmeticException fault;
    private int marker;

    public ArithmeticMidletProof() {
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        pixels = new int[4];
        copied = new int[4];
    }

    private int divideColor(int color, int divisor) {
        return color / divisor;
    }

    protected void startApp() {
        try {
            marker = 7 / (marker - marker);
        } catch (ArithmeticException error) {
            fault = error;
        }
        graphics.setColor(divideColor(0x2468ac, 2));
        graphics.fillRect(0, 0, 2, 2);
        image.getRGB(pixels, 0, 2, 0, 0, 2, 2);
        System.arraycopy(pixels, 0, copied, 1, 3);
        marker = 42;
        notifyPaused();
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
