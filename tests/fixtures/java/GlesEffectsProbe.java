// SPDX-License-Identifier: GPL-3.0-only
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import javax.microedition.khronos.egl.*;
import javax.microedition.khronos.opengles.GL11;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class GlesEffectsProbe extends MIDlet {
    static int done;
    static int alphaRejected;
    static int alphaAccepted;
    static int linearFogPixel;
    static int exp2FogPixel;
    static int coplanarWithoutOffset;
    static int coplanarWithOffset;
    static int glError;

    private static int readCenter(GL11 gl, ByteBuffer buf) {
        buf.clear();
        gl.glReadPixels(8, 8, 1, 1, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, buf);
        int r = buf.get(0) & 0xff;
        int g = buf.get(1) & 0xff;
        int b = buf.get(2) & 0xff;
        int a = buf.get(3) & 0xff;
        return (a << 24) | (r << 16) | (g << 8) | b;
    }

    private static FloatBuffer quadAtZ(float z) {
        float[] v = {
            -1.0f, -1.0f, z,
             1.0f, -1.0f, z,
             1.0f,  1.0f, z,
            -1.0f,  1.0f, z,
        };
        FloatBuffer fb = ByteBuffer.allocateDirect(v.length * 4).asFloatBuffer();
        fb.put(v);
        fb.position(0);
        return fb;
    }

    protected void startApp() {
        EGL10 egl = (EGL10) EGLContext.getEGL();
        EGLDisplay display = egl.eglGetDisplay(EGL10.EGL_DEFAULT_DISPLAY);
        egl.eglInitialize(display, new int[2]);
        EGLConfig[] configs = new EGLConfig[1];
        egl.eglChooseConfig(display, new int[] { EGL10.EGL_NONE }, configs, 1, new int[1]);
        Image image = Image.createImage(16, 16);
        EGLSurface surface = egl.eglCreatePixmapSurface(display, configs[0], image.getGraphics(), null);
        EGLContext context = egl.eglCreateContext(display, configs[0], EGL10.EGL_NO_CONTEXT, null);
        egl.eglMakeCurrent(display, surface, surface, context);
        GL11 gl = (GL11) context.getGL();
        ByteBuffer px = ByteBuffer.allocateDirect(4);
        FloatBuffer quad = quadAtZ(-2.0f);

        gl.glViewport(0, 0, 16, 16);
        gl.glMatrixMode(GL11.GL_PROJECTION);
        gl.glLoadIdentity();
        gl.glOrthof(-1.0f, 1.0f, -1.0f, 1.0f, 0.5f, 5.0f);
        gl.glMatrixMode(GL11.GL_MODELVIEW);
        gl.glLoadIdentity();
        gl.glEnableClientState(GL11.GL_VERTEX_ARRAY);
        gl.glVertexPointer(3, GL11.GL_FLOAT, 0, quad);

        // 1. Alpha testing: reject alpha=0.25, accept alpha=0.75 with GL_GREATER 0.5.
        gl.glDisable(GL11.GL_DEPTH_TEST);
        gl.glClearColor(1.0f, 0.0f, 0.0f, 1.0f);
        gl.glClear(GL11.GL_COLOR_BUFFER_BIT);
        gl.glEnable(GL11.GL_ALPHA_TEST);
        gl.glAlphaFunc(GL11.GL_GREATER, 0.5f);
        gl.glColor4f(0.0f, 1.0f, 0.0f, 0.25f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        alphaRejected = readCenter(gl, px);
        gl.glColor4f(0.0f, 1.0f, 0.0f, 0.75f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        alphaAccepted = readCenter(gl, px);
        gl.glDisable(GL11.GL_ALPHA_TEST);

        // 2. Fog: Linear (start=1, end=3, dist=2 => f=0.5) and Exp2 (density=0.5, dist=2 => f=exp(-1)).
        gl.glEnable(GL11.GL_FOG);
        gl.glFogfv(GL11.GL_FOG_COLOR, new float[] { 0.0f, 0.0f, 1.0f, 1.0f }, 0);
        gl.glFogf(GL11.GL_FOG_MODE, GL11.GL_LINEAR);
        gl.glFogf(GL11.GL_FOG_START, 1.0f);
        gl.glFogf(GL11.GL_FOG_END, 3.0f);
        gl.glColor4f(1.0f, 1.0f, 1.0f, 1.0f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        linearFogPixel = readCenter(gl, px);

        gl.glFogf(GL11.GL_FOG_MODE, GL11.GL_EXP2);
        gl.glFogf(GL11.GL_FOG_DENSITY, 0.5f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        exp2FogPixel = readCenter(gl, px);
        gl.glDisable(GL11.GL_FOG);

        // 3. Polygon offset: coplanar green quad loses GL_LESS without offset, wins with negative units.
        gl.glEnable(GL11.GL_DEPTH_TEST);
        gl.glDepthFunc(GL11.GL_LESS);
        gl.glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
        gl.glClearDepthf(1.0f);
        gl.glClear(GL11.GL_COLOR_BUFFER_BIT | GL11.GL_DEPTH_BUFFER_BIT);
        gl.glColor4f(1.0f, 0.0f, 0.0f, 1.0f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);

        gl.glColor4f(0.0f, 1.0f, 0.0f, 1.0f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        coplanarWithoutOffset = readCenter(gl, px);

        gl.glEnable(GL11.GL_POLYGON_OFFSET_FILL);
        gl.glPolygonOffset(0.0f, -10.0f);
        gl.glDrawArrays(GL11.GL_TRIANGLE_FAN, 0, 4);
        coplanarWithOffset = readCenter(gl, px);
        gl.glDisable(GL11.GL_POLYGON_OFFSET_FILL);

        glError = gl.glGetError();
        done = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
