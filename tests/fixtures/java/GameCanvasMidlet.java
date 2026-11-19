// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class GameCanvasMidlet extends MIDlet {
    public GameCanvasProof canvas;

    public GameCanvasMidlet() { super(); }

    protected void startApp() {
        canvas = new GameCanvasProof();
        canvas.prepareGraphics();
        Display.getDisplay(this).setCurrent(canvas);
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
