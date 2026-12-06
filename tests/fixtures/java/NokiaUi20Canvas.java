// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

final class NokiaUi20Canvas extends Canvas {
    protected void paint(Graphics g) {
        g.setColor(0x00102030);
        g.fillRect(0, 0, getWidth(), getHeight());
    }

    protected void pointerPressed(int x, int y) {
        NokiaUi20Probe.canvasPointerEvents++;
    }

    protected void pointerDragged(int x, int y) {
        NokiaUi20Probe.canvasPointerEvents++;
    }

    protected void pointerReleased(int x, int y) {
        NokiaUi20Probe.canvasPointerEvents++;
    }
}
