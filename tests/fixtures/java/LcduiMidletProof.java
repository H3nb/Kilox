// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Graphics;
public final class LcduiMidletProof extends MIDlet {
    private Image image;
    private Graphics graphics;
    public LcduiMidletProof() {
        image = Image.createImage(2, 2);
        graphics = image.getGraphics();
        graphics.setColor(0x123456);
    }
    protected void startApp() { graphics.fillRect(0, 0, 2, 2); notifyPaused(); }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
