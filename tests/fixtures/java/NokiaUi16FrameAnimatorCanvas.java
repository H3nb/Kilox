// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;

final class NokiaUi16FrameAnimatorCanvas extends Canvas {
    private final NokiaUi16FrameAnimatorProbe owner;

    NokiaUi16FrameAnimatorCanvas(NokiaUi16FrameAnimatorProbe owner) {
        this.owner = owner;
    }

    protected void paint(Graphics g) {}

    protected void keyPressed(int keyCode) {
        this.owner.handleKey(keyCode);
    }
}
