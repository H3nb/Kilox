// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.FullCanvas;
import javax.microedition.lcdui.Graphics;

final class NokiaUi11FullCanvas extends FullCanvas {
    protected void paint(Graphics g) {
        g.setColor(0x00000000);
        g.fillRect(0, 0, getWidth(), getHeight());
    }
}
