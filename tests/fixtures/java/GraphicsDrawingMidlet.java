// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class GraphicsDrawingMidlet extends MIDlet {
    public GraphicsDrawingMidlet() { super(); }
    protected void startApp() { Display.getDisplay(this).setCurrent(new GraphicsDrawingCanvas()); }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
