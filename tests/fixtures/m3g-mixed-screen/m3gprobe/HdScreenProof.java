// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import java.nio.ByteBuffer;
import javax.microedition.khronos.egl.*;
import javax.microedition.khronos.opengles.GL11;
import javax.microedition.m3g.Background;
import javax.microedition.midlet.MIDlet;
import javax.microedition.m3g.Appearance;
import javax.microedition.m3g.Camera;
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;

public class HdScreenProof extends MIDlet {
    public static int logicalWidth, logicalHeight, viewportWidth, viewportHeight;
    public static int pointerX, pointerY, frames, drawing;
    public static int readPixel, readAgain, imagePixel, copyAreaRejected, glError;

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new Scene());
    }

    private static class Scene extends Canvas {
        private final Camera camera = new Camera();
        private final VertexBuffer square = new VertexBuffer();
        private final VertexBuffer inset = new VertexBuffer();
        private final int[] red = {0x80ff0000, 0x80ff0000};
        private final int[] green = {0x8000ff00, 0x8000ff00};
        private final int[] blue = {0x800000ff};
        private final TriangleStripArray strip = new TriangleStripArray(0, new int[] {4});
        private final Appearance appearance = new Appearance();

        Scene() {
            camera.setParallel(2.0f, 1.0f, 1.0f, 9.0f);
            VertexArray vertices = new VertexArray(4, 3, 1);
            vertices.set(0, 4, new byte[] {-1, -1, 0, 1, -1, 0, -1, 1, 0, 1, 1, 0});
            square.setPositions(vertices, 1.0f, new float[] {0.0f, 0.0f, -2.0f});
            square.setDefaultColor(0xff3050e0);
            inset.setPositions(vertices, 0.6f, new float[] {0.0f, 0.0f, -2.0f});
            inset.setDefaultColor(0xffd02030);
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
            if (pointerX != 0) {
                g.setColor(0x40c0a0);
                g.fillRect(4, 4, 1, 1);
            }
            drawing++;
            Graphics3D m3g = Graphics3D.getInstance();
            m3g.bindTarget(g, true, 0);
            m3g.setViewport(16, 24, 128, 128);
            viewportWidth = m3g.getViewportWidth();
            viewportHeight = m3g.getViewportHeight();
            m3g.setCamera(camera, null);
            for (int i = 0; i < 4; i++) {
                m3g.render(square, strip, appearance, null);
            }
            m3g.releaseTarget();
            g.setColor(0xf08020);
            g.fillRect(21, 29, 4, 3);
            g.drawRGB(red, 0, 1, 82, 80, 1, 2, true);
            g.drawRGB(green, 0, 1, 82, 80, 1, 2, true);
            g.drawRGB(red, 0, 1, 90, 80, 1, 2, true);
            m3g.bindTarget(g, true, 0);
            m3g.setViewport(81, 65, 32, 32);
            for (int i = 0; i < 4; i++) {
                m3g.render(inset, strip, appearance, null);
            }
            m3g.releaseTarget();
            g.drawRGB(blue, 0, 1, 90, 81, 1, 1, true);
            g.setColor(0x80e030);
            g.fillRect(pointerX, pointerY, 1, 1);
            if (pointerX == 120) {
                observe(m3g, g);
            }
            frames++;
        }

        private void observe(Graphics3D m3g, Graphics g) {
            EGL10 egl = (EGL10) EGLContext.getEGL();
            EGLDisplay display = egl.eglGetDisplay(EGL10.EGL_DEFAULT_DISPLAY);
            egl.eglInitialize(display, new int[2]);
            EGLConfig[] configs = new EGLConfig[1];
            egl.eglChooseConfig(display, new int[] {EGL10.EGL_NONE}, configs, 1, new int[1]);
            EGLSurface window = egl.eglCreateWindowSurface(display, configs[0], g, null);
            EGLContext context = egl.eglCreateContext(display, configs[0], EGL10.EGL_NO_CONTEXT, null);
            egl.eglMakeCurrent(display, window, window, context);
            GL11 gl = (GL11) context.getGL();
            ByteBuffer bytes = ByteBuffer.allocateDirect(4);
            gl.glReadPixels(82, logicalHeight - 81, 1, 1, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, bytes);
            readPixel = packedArgb(bytes);
            gl.glReadPixels(90, logicalHeight - 82, 1, 1, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, bytes);
            readAgain = packedArgb(bytes);
            glError = gl.glGetError();
            egl.eglMakeCurrent(display, EGL10.EGL_NO_SURFACE, EGL10.EGL_NO_SURFACE, EGL10.EGL_NO_CONTEXT);
            egl.eglDestroyContext(display, context);
            egl.eglDestroySurface(display, window);
            try {
                g.copyArea(0, 0, 1, 1, 1, 1, Graphics.TOP | Graphics.LEFT);
            } catch (IllegalStateException expected) {
                copyAreaRejected = 1;
            }

            Image mutable = Image.createImage(2, 2);
            Background paint = new Background();
            paint.setColor(0xffc0316a);
            m3g.bindTarget(mutable.getGraphics(), false, 0);
            m3g.clear(paint);
            m3g.releaseTarget();
            int[] read = new int[4];
            mutable.getRGB(read, 0, 2, 0, 0, 2, 2);
            imagePixel = read[0];
            g.drawImage(mutable, 110, 120, Graphics.TOP | Graphics.LEFT);
        }

        private static int packedArgb(ByteBuffer bytes) {
            return ((bytes.get(3) & 255) << 24) | ((bytes.get(0) & 255) << 16)
                | ((bytes.get(1) & 255) << 8) | (bytes.get(2) & 255);
        }
    }
}
