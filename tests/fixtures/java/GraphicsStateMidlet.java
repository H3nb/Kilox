// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class GraphicsStateMidlet extends MIDlet {
    public GraphicsStateMidlet() { super(); }
    protected void startApp() { Display.getDisplay(this).setCurrent(new GraphicsStateCanvas()); }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
