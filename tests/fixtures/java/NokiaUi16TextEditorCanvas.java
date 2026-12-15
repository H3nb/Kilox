// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

public final class NokiaUi16TextEditorCanvas extends Canvas {
    private final NokiaUi16TextEditorProbe owner;

    public NokiaUi16TextEditorCanvas(NokiaUi16TextEditorProbe owner) {
        this.owner = owner;
        setFullScreenMode(true);
    }

    protected void paint(Graphics g) {
        // Fill with solid green so overlay pixels are clearly distinguishable.
        g.setColor(0x0000FF00);
        g.fillRect(0, 0, getWidth(), getHeight());
        // Apply a deliberate transform/clip before returning to verify overlay paint resets & restores cleanly.
        g.translate(7, 9);
        g.setClip(0, 0, 10, 10);
        g.setColor(0x00123456);
        NokiaUi16TextEditorProbe.paintCount++;
        this.owner.syncStats();
    }

    protected void pointerPressed(int x, int y) {
        NokiaUi16TextEditorProbe.canvasPointerCount++;
        NokiaUi16TextEditorProbe.lastCanvasPointerX = x;
        NokiaUi16TextEditorProbe.lastCanvasPointerY = y;
        this.owner.syncStats();
    }

    protected void keyPressed(int keyCode) {
        if (this.owner.handleControlKey(keyCode)) {
            this.owner.syncStats();
            return;
        }
        NokiaUi16TextEditorProbe.canvasKeyCount++;
        NokiaUi16TextEditorProbe.lastCanvasKey = keyCode;
        this.owner.syncStats();
    }
}
