// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;
import org.j2mevm.probe.SessionClock;

public final class GraphicsStateCanvas extends Canvas {
    private Graphics retained;
    private int result;
    public GraphicsStateCanvas() { super(); }
    protected void paint(Graphics g) {
        retained = g;
        result = GraphicsStateProof.inspect(g);
        SessionClock.delayNanos(10);
        if (result == 42) result = GraphicsStateProof.finishGraphics(g);
    }
    protected void keyPressed(int key) { result = retained.getColor(); }
    protected void keyReleased(int key) { retained.setGrayScale(300); }
}
