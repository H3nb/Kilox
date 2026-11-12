// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;
public final class CompositionMidlet extends MIDlet {
    private CompositionCanvas canvas;
    public CompositionMidlet() { super(); }
    protected void startApp() {
        canvas = new CompositionCanvas();
        Display.getDisplay(this).setCurrent(canvas);
    }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
