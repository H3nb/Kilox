// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

public final class NokiaUi16GesturesCanvas extends Canvas {
    private final NokiaUi16GesturesProbe probe;

    public NokiaUi16GesturesCanvas(NokiaUi16GesturesProbe probe) {
        this.probe = probe;
    }

    protected void paint(Graphics g) {
        g.setColor(0x00FFFFFF);
        g.fillRect(0, 0, getWidth(), getHeight());
    }

    protected void keyPressed(int keyCode) {
        if (keyCode == 49) { // '1': explicitly register defaultZone to verify no duplicate dispatch
            this.probe.registerDefaultZoneExplicitly();
        } else if (keyCode == 50) { // '2': switch to Form with CustomItem
            this.probe.showCustomItemForm();
        }
    }
}
