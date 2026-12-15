// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

final class NokiaUi16LifecycleCanvas extends Canvas {
    private final NokiaUi16LifecycleOrientationProbe owner;

    NokiaUi16LifecycleCanvas(NokiaUi16LifecycleOrientationProbe owner) {
        this.owner = owner;
    }

    protected void sizeChanged(int w, int h) {
        NokiaUi16LifecycleOrientationProbe.sizeChangedCount++;
        NokiaUi16LifecycleOrientationProbe.lastSizeW = w;
        NokiaUi16LifecycleOrientationProbe.lastSizeH = h;
    }

    protected void keyPressed(int keyCode) {
        this.owner.handleKey(keyCode);
    }

    protected void paint(Graphics g) {
        g.setColor(0x002244);
        g.fillRect(0, 0, getWidth(), getHeight());
    }
}
