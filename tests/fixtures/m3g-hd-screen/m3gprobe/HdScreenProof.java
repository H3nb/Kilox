// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;
import javax.microedition.m3g.Appearance;
import javax.microedition.m3g.Camera;
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;

public class HdScreenProof extends MIDlet {
    public static int logicalWidth, logicalHeight, viewportWidth, viewportHeight;
    public static int pointerX, pointerY, frames;

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new Scene());
    }

    private static class Scene extends Canvas {
        private final Camera camera = new Camera();
        private final VertexBuffer square = new VertexBuffer();
        private final TriangleStripArray strip = new TriangleStripArray(0, new int[] {4});
        private final Appearance appearance = new Appearance();

        Scene() {
            camera.setParallel(2.0f, 1.0f, 1.0f, 9.0f);
            VertexArray vertices = new VertexArray(4, 3, 1);
            vertices.set(0, 4, new byte[] {-1, -1, 0, 1, -1, 0, -1, 1, 0, 1, 1, 0});
            square.setPositions(vertices, 1.0f, new float[] {0.0f, 0.0f, -2.0f});
            square.setDefaultColor(0xff3050e0);
        }

        protected void pointerPressed(int x, int y) {
            pointerX = x;
            pointerY = y;
            repaint();
        }

        protected void paint(Graphics g) {
            logicalWidth = getWidth();
            logicalHeight = getHeight();
            g.setColor(0x102030);
            g.fillRect(0, 0, logicalWidth, logicalHeight);
            Graphics3D m3g = Graphics3D.getInstance();
            m3g.bindTarget(g, true, 0);
            m3g.setViewport(16, 24, 128, 128);
            viewportWidth = m3g.getViewportWidth();
            viewportHeight = m3g.getViewportHeight();
            m3g.setCamera(camera, null);
            for (int i = 0; i < 8; i++) {
                m3g.render(square, strip, appearance, null);
            }
            m3g.releaseTarget();
            g.setColor(0xf08020);
            g.fillRect(21, 29, 4, 3);
            g.setColor(0x80e030);
            g.fillRect(pointerX, pointerY, 1, 1);
            frames++;
        }
    }
}
