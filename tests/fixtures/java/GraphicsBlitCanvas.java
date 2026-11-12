// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;
import org.j2mevm.probe.SessionClock;

public final class GraphicsBlitCanvas extends Canvas {
    private Graphics retained;
    private int result;
    public GraphicsBlitCanvas() { super(); }
    protected void paint(Graphics g) {
        retained = g;
        GraphicsBlitProof.setup();
        GraphicsBlitProof.first(g);
        result = 1;
        SessionClock.delayNanos(10);
        result = GraphicsBlitProof.second(g);
        try { g.copyArea(0, 0, 0, 0, 0, 0, 0); result = -2;
        } catch (IllegalStateException error) { if (result != 42) result = -3; }
    }
    protected void keyPressed(int key) { GraphicsBlitProof.expired(retained, key); }
}
