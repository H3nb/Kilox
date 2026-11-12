// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class GraphicsBlitMidlet extends MIDlet {
    public GraphicsBlitMidlet() { super(); }
    protected void startApp() { Display.getDisplay(this).setCurrent(new GraphicsBlitCanvas()); }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
