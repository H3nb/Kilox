// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

public final class NokiaUi16CategoryTactileCanvas extends Canvas {
    private final NokiaUi16CategoryTactileProbe probe;

    public NokiaUi16CategoryTactileCanvas(NokiaUi16CategoryTactileProbe probe) {
        this.probe = probe;
        setFullScreenMode(true);
    }

    protected void paint(Graphics g) {
        NokiaUi16CategoryTactileProbe.paintCount++;
        g.setColor(0x0000FF00);
        g.fillRect(0, 0, getWidth(), getHeight());
    }

    protected void pointerPressed(int x, int y) {
        NokiaUi16CategoryTactileProbe.canvasPointerCount++;
        NokiaUi16CategoryTactileProbe.lastPointerX = x;
        NokiaUi16CategoryTactileProbe.lastPointerY = y;
    }

    protected void keyPressed(int keyCode) {
        NokiaUi16CategoryTactileProbe.canvasKeyCount++;
        NokiaUi16CategoryTactileProbe.lastCanvasKey = keyCode;
        this.probe.onKey(keyCode);
    }
}
