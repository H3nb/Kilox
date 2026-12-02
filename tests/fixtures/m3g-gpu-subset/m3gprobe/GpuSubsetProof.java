// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;
import javax.microedition.m3g.Appearance;
import javax.microedition.m3g.Background;
import javax.microedition.m3g.Camera;
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.Image2D;
import javax.microedition.m3g.Texture2D;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;

public class GpuSubsetProof extends MIDlet {
    public static Image rendered;

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        rendered = Image.createImage(32, 32);
        Graphics3D g3d = Graphics3D.getInstance();
        g3d.bindTarget(rendered.getGraphics(), true, 0);
        Background background = new Background();
        background.setColor(0xff102030);
        g3d.clear(background);

        Camera camera = new Camera();
        camera.setParallel(4.0f, 1.0f, 1.0f, 9.0f);
        g3d.setCamera(camera, null);

        VertexArray square = new VertexArray(4, 3, 1);
        square.set(0, 4, new byte[] {-1, -1, 0, 1, -1, 0, -1, 1, 0, 1, 1, 0});
        TriangleStripArray strip = new TriangleStripArray(new int[] {0, 1, 2, 3}, new int[] {4});
        VertexArray uv = new VertexArray(4, 2, 1);
        uv.set(0, 4, new byte[] {0, 1, 1, 1, 0, 0, 1, 0});
        VertexBuffer near = new VertexBuffer();
        near.setPositions(square, 0.5f, new float[] {0.0f, 0.0f, -2.0f});
        near.setTexCoords(0, uv, 1.0f, null);
        Image2D fourColors = new Image2D(Image2D.RGB, 2, 2, new byte[] {
            (byte) 240, 16, 32, 16, 32, (byte) 240,
            (byte) 208, (byte) 128, 32, (byte) 160, 32, (byte) 128
        });
        Texture2D texture = new Texture2D(fourColors);
        texture.setBlending(Texture2D.FUNC_REPLACE);
        texture.setWrapping(Texture2D.WRAP_CLAMP, Texture2D.WRAP_CLAMP);
        Appearance textured = new Appearance();
        textured.setTexture(0, texture);
        g3d.render(near, strip, textured, null);

        VertexBuffer far = new VertexBuffer();
        far.setPositions(square, 1.5f, new float[] {0.0f, 0.0f, -5.0f});
        far.setDefaultColor(0xff20a030);
        g3d.render(far, strip, new Appearance(), null);
        g3d.releaseTarget();
        Display.getDisplay(this).setCurrent(new ResultCanvas());
    }

    private static class ResultCanvas extends Canvas {
        ResultCanvas() {
            setFullScreenMode(true);
        }

        protected void paint(Graphics graphics) {
            graphics.drawImage(rendered, 0, 0, 0); // Default top-left anchor.
        }
    }
}
