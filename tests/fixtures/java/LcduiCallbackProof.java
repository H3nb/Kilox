// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Graphics;
public final class LcduiCallbackProof {
    private Image image;
    private Graphics graphics;
    public LcduiCallbackProof() {
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        graphics.setColor(0x123456);
    }
    public void paintImage() { graphics.fillRect(0, 0, 2, 2); }
}
