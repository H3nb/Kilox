// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class CanvasSceneMidlet extends MIDlet {
    private Display display;
    private CanvasScene canvas;

    public CanvasSceneMidlet() {
    }

    protected void startApp() {
        if (canvas == null) {
            display = Display.getDisplay(this);
            canvas = new CanvasScene(display);
        }
        canvas.serviceRepaints();
        display.setCurrent(canvas);
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
