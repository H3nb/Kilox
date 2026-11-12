// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;
import org.j2mevm.probe.SessionClock;

public final class GraphicsDrawingCanvas extends Canvas {
    private Graphics retained;
    private int result;
    public GraphicsDrawingCanvas() { super(); }
    protected void paint(Graphics g) {
        retained = g;
        GraphicsDrawingProof.first(g);
        result = 1;
        SessionClock.delayNanos(10);
        result = GraphicsDrawingProof.second(g);
    }
    protected void keyPressed(int key) {
        if (key == 1) retained.drawLine(0, 0, 0, 0);
        else if (key == 2) retained.drawRect(0, 0, -1, 0);
        else retained.fillTriangle(0, 0, 0, 0, 0, 0);
    }
}
