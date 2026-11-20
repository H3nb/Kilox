// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public final class FillArcProof {
    private static Image image;
    private static Graphics pen;
    private static int[] pixels;

    public static int answer() {
        image = Image.createImage(9, 5);
        pen = image.getGraphics();
        pen.setColor(0xff0000);
        pen.fillArc(0, 0, 9, 5, 0, 45);
        pen.setColor(0x0000ff);
        pen.translate(1, 0);
        pen.setClip(5, 3, 3, 2);
        return clockwise();
    }

    private static int clockwise() {
        pen.fillArc(-1, 0, 9, 5, 0, -45);
        pen.setColor(0x00aa00);
        pen.drawArc(-1, 0, 8, 4, 0, -90);
        pixels = new int[45];
        image.getRGB(pixels, 0, 9, 0, 0, 9, 5);
        return 42;
    }
}
