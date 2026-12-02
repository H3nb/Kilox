// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class StartupSelectionMidlet extends MIDlet {
    static int selected;

    protected void startApp() {
        Display display = Display.getDisplay(this);
        Canvas view = new StartupSelectionCanvas();
        display.setCurrent(view);
        while (display.getCurrent() != view) {
            display.setCurrent(view);
        }
        selected = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class StartupSelectionCanvas extends Canvas {
    protected void paint(Graphics graphics) {
        graphics.setColor(0x285b7d);
        graphics.fillRect(0, 0, getWidth(), getHeight());
    }
}
