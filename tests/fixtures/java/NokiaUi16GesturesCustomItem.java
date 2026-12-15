// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.CustomItem;
import javax.microedition.lcdui.Graphics;

public final class NokiaUi16GesturesCustomItem extends CustomItem {
    public NokiaUi16GesturesCustomItem() {
        super(null);
    }

    protected int getMinContentWidth() {
        return 120;
    }

    protected int getMinContentHeight() {
        return 80;
    }

    protected int getPrefContentWidth(int height) {
        return 120;
    }

    protected int getPrefContentHeight(int width) {
        return 80;
    }

    protected void paint(Graphics g, int w, int h) {
        g.setColor(0x00EEEEEE);
        g.fillRect(0, 0, w, h);
    }

    protected void pointerPressed(int x, int y) {
        NokiaUi16GesturesProbe.customPointerEvents++;
    }

    protected void pointerReleased(int x, int y) {
        NokiaUi16GesturesProbe.customPointerEvents++;
    }
}
