// SPDX-License-Identifier: GPL-3.0-only
import java.nio.BufferOverflowException;
import java.nio.BufferUnderflowException;
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.nio.ShortBuffer;
import javax.microedition.khronos.egl.*;
import javax.microedition.khronos.opengles.GL11;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class GlesProbe extends MIDlet {
    static int stage;
    static int center;
    static int corner;
    static int copied;
    static int restoredTexture;

    private static boolean buffers() {
        byte[] backing = {1, 2, 3, 4, 5, 6, 7, 8};
        ByteBuffer bytes = ByteBuffer.wrap(backing, 1, 6);
        if (bytes.position() != 1 || bytes.limit() != 7 || bytes.capacity() != 8) return false;
        ByteBuffer slice = bytes.slice();
        if (!slice.hasArray() || slice.array() != backing || slice.arrayOffset() != 1) return false;
        ShortBuffer shorts = slice.asShortBuffer();
        if (shorts.hasArray() || shorts.isDirect() || shorts.capacity() != 3) return false;
        shorts.put(0, (short) 0x12ab);
        if (backing[1] != (byte) 0xab || backing[2] != 0x12 || bytes.position() != 1) return false;

        slice.putInt(1, 0x78563412);
        if (bytes.getInt(2) != 0x78563412 || slice.position() != 0) return false;
        FloatBuffer floats = ByteBuffer.allocateDirect(16).asFloatBuffer();
        if (!floats.isDirect() || floats.hasArray()) return false;
        floats.put(1.5f).put(-2.0f);
        floats.flip();
        float[] result = new float[2];
        floats.get(result);
        if (result[0] != 1.5f || result[1] != -2.0f) return false;
        try {
            floats.get();
            return false;
        } catch (BufferUnderflowException expected) {
            if (floats.position() != 2) return false;
        }
        try {
            floats.put(3.0f);
            return false;
        } catch (BufferOverflowException expected) {
            if (floats.position() != 2) return false;
        }
        int[] values = {10, 20, 30, 40, 50};
        IntBuffer source = IntBuffer.wrap(values, 0, 4);
        IntBuffer destination = IntBuffer.wrap(values, 1, 4);
        destination.put(source);
        return values[1] == 10 && values[2] == 20 && values[4] == 40
                && source.position() == 4 && destination.position() == 5;
    }

    private static int pixel(GL11 gl, int x, int y, ByteBuffer bytes) {
        gl.glReadPixels(x, y, 1, 1, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, bytes);
        if (bytes.position() != 1 || gl.glGetError() != GL11.GL_NO_ERROR) return 0;
        return ((bytes.get(4) & 255) << 24) | ((bytes.get(1) & 255) << 16)
                | ((bytes.get(2) & 255) << 8) | (bytes.get(3) & 255);
    }

    private static boolean textures(GL11 gl, ByteBuffer pixel, int[] names) {
        gl.glDisable(GL11.GL_DEPTH_TEST);
        FloatBuffer quad = ByteBuffer.allocateDirect(32).asFloatBuffer();
        quad.put(new float[] {-1, -1, 1, -1, -1, 1, 1, 1}).flip();
        gl.glVertexPointer(2, GL11.GL_FLOAT, 0, quad);
        FloatBuffer uv = ByteBuffer.allocateDirect(32).asFloatBuffer();
        uv.put(new float[] {0, 0, 1, 0, 0, 1, 1, 1}).flip();
        int[] buffer = new int[1];
        gl.glGenBuffers(1, buffer, 0);
        gl.glBindBuffer(GL11.GL_ARRAY_BUFFER, buffer[0]);
        gl.glBufferData(GL11.GL_ARRAY_BUFFER, 32, uv, GL11.GL_STATIC_DRAW);
        gl.glTexCoordPointer(2, GL11.GL_FLOAT, 0, 0);
        gl.glBindBuffer(GL11.GL_ARRAY_BUFFER, 0);
        gl.glEnableClientState(GL11.GL_TEXTURE_COORD_ARRAY);
        gl.glGenTextures(2, names, 0);
        if (names[0] == names[1] || gl.glIsTexture(names[0])) return false;
        gl.glBindTexture(GL11.GL_TEXTURE_2D, names[0]);
        if (!gl.glIsTexture(names[0])) return false;
        gl.glEnable(GL11.GL_TEXTURE_2D);
        gl.glTexEnvx(GL11.GL_TEXTURE_ENV, GL11.GL_TEXTURE_ENV_MODE, GL11.GL_REPLACE);
        ByteBuffer image = ByteBuffer.wrap(new byte[] {
            0, -1, 0, 0, 0, -1, 0, 42, 42, 0, 0, -1, -1, -1, -1
        }, 1, 14);
        gl.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGB, 2, 2, 0,
                GL11.GL_RGB, GL11.GL_UNSIGNED_BYTE, image);
        if (image.position() != 1 || gl.glGetError() != GL11.GL_NO_ERROR) return false;
        gl.glColor4f(1, 0, 1, 1);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (pixel(gl, 3, 3, pixel) != 0xffff00ff) return false;
        gl.glTexParameterf(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_NEAREST);
        gl.glTexParameterx(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MAG_FILTER, GL11.GL_NEAREST);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (pixel(gl, 3, 3, pixel) != 0xffff0000 || pixel(gl, 12, 3, pixel) != 0xff00ff00
                || pixel(gl, 3, 12, pixel) != 0xff0000ff || pixel(gl, 12, 12, pixel) != 0xffffffff) return false;

        gl.glDisableClientState(GL11.GL_TEXTURE_COORD_ARRAY);
        gl.glMultiTexCoord4f(GL11.GL_TEXTURE0, 0.125f, 0.125f, 0, 0.5f);
        gl.glMatrixMode(GL11.GL_TEXTURE);
        gl.glTranslatef(0.5f, 0, 0);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (pixel(gl, 3, 3, pixel) != 0xff00ff00) return false;
        gl.glLoadIdentity();
        gl.glMatrixMode(GL11.GL_MODELVIEW);
        gl.glEnableClientState(GL11.GL_TEXTURE_COORD_ARRAY);

        gl.glActiveTexture(GL11.GL_TEXTURE1);
        gl.glBindTexture(GL11.GL_TEXTURE_2D, names[1]);
        ShortBuffer cyan = ShortBuffer.wrap(new short[] {(short) 0x07ff});
        gl.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGB, 1, 1, 0,
                GL11.GL_RGB, GL11.GL_UNSIGNED_SHORT_5_6_5, cyan);
        gl.glClientActiveTexture(GL11.GL_TEXTURE1);
        FloatBuffer uv1 = ByteBuffer.allocateDirect(32).asFloatBuffer();
        uv1.put(new float[] {0, 0, 0, 0, 0, 0, 0, 0}).flip();
        gl.glTexCoordPointer(2, GL11.GL_FLOAT, 0, uv1);
        gl.glEnableClientState(GL11.GL_TEXTURE_COORD_ARRAY);
        gl.glEnable(GL11.GL_TEXTURE_2D);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (cyan.position() != 0 || pixel(gl, 3, 3, pixel) != 0xff000000
                || pixel(gl, 12, 12, pixel) != 0xff00ffff) return false;
        gl.glDeleteTextures(1, names, 1);
        gl.glGetIntegerv(GL11.GL_TEXTURE_BINDING_2D, buffer, 0);
        if (buffer[0] != 0 || gl.glIsTexture(names[1])) return false;
        gl.glDisable(GL11.GL_TEXTURE_2D);
        gl.glDisableClientState(GL11.GL_TEXTURE_COORD_ARRAY);
        gl.glClientActiveTexture(GL11.GL_TEXTURE0);

        gl.glActiveTexture(GL11.GL_TEXTURE0);
        gl.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_NEAREST_MIPMAP_NEAREST);
        gl.glTexImage2D(GL11.GL_TEXTURE_2D, 1, GL11.GL_RGB, 1, 1, 0,
                GL11.GL_RGB, GL11.GL_UNSIGNED_BYTE, ByteBuffer.wrap(new byte[] {0, -1, 0}));
        gl.glViewport(0, 0, 1, 1);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (pixel(gl, 0, 0, pixel) != 0xff00ff00) return false;
        gl.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_NEAREST_MIPMAP_LINEAR);
        gl.glViewport(0, 0, 2, 2);
        gl.glMatrixMode(GL11.GL_TEXTURE);
        gl.glScalef(1.41421356f, 1.41421356f, 1);
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        int betweenLevels = pixel(gl, 0, 0, pixel);
        int red = betweenLevels >>> 16 & 255, green = betweenLevels >>> 8 & 255;
        if (red < 127 || red > 128 || green < 127 || green > 128
                || (betweenLevels & 0xff0000ff) != 0xff000000) return false;
        gl.glLoadIdentity();
        gl.glMatrixMode(GL11.GL_MODELVIEW);
        gl.glViewport(0, 0, 1, 1);
        gl.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_GENERATE_MIPMAP, GL11.GL_TRUE);
        gl.glTexSubImage2D(GL11.GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL11.GL_RGB,
                GL11.GL_UNSIGNED_SHORT_5_6_5, ShortBuffer.wrap(new short[] {0}));
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        if (pixel(gl, 0, 0, pixel) != 0xff408080) return false;
        gl.glTexSubImage2D(GL11.GL_TEXTURE_2D, 0, 2, 0, 1, 1, GL11.GL_RGB,
                GL11.GL_UNSIGNED_BYTE, image);
        if (gl.glGetError() != GL11.GL_INVALID_VALUE) return false;
        gl.glViewport(0, 0, 16, 16);
        return true;
    }

    protected void startApp() {
        if (!buffers()) return;
        stage = 1;
        EGL11 egl = (EGL11) EGLContext.getEGL();
        EGLDisplay display = egl.eglGetDisplay(EGL11.EGL_DEFAULT_DISPLAY);
        int[] version = new int[2];
        if (!egl.eglInitialize(display, version) || version[0] != 1 || version[1] != 1) return;
        int[] count = new int[1];
        EGLConfig[] configs = new EGLConfig[1];
        int[] requested = {EGL11.EGL_SURFACE_TYPE, EGL11.EGL_PBUFFER_BIT, EGL11.EGL_NONE};
        if (!egl.eglChooseConfig(display, requested, configs, 1, count) || count[0] != 1) return;
        int[] size = {EGL11.EGL_WIDTH, 16, EGL11.EGL_HEIGHT, 16, EGL11.EGL_NONE};
        EGLSurface surface = egl.eglCreatePbufferSurface(display, configs[0], size);
        EGLContext context = egl.eglCreateContext(display, configs[0], EGL11.EGL_NO_CONTEXT, null);
        if (!egl.eglMakeCurrent(display, surface, surface, context)) return;
        if (egl.eglGetCurrentContext() != context || !egl.eglQuerySurface(display, surface, EGL11.EGL_WIDTH, count)
                || count[0] != 16) return;
        GL11 gl = (GL11) context.getGL();
        if (!"Kilox fixed-function renderer".equals(gl.glGetString(GL11.GL_RENDERER))) return;
        gl.glClearColor(1, 0, 0, 1);
        gl.glClear(GL11.GL_COLOR_BUFFER_BIT | GL11.GL_DEPTH_BUFFER_BIT);
        gl.glEnable(GL11.GL_DEPTH_TEST);
        gl.glEnableClientState(GL11.GL_VERTEX_ARRAY);
        FloatBuffer points = ByteBuffer.allocateDirect(36).asFloatBuffer();
        points.put(new float[] {-1, -1, 0, 1, -1, 0, 0, 1, 0});
        points.flip();
        gl.glVertexPointer(3, GL11.GL_FLOAT, 0, points);
        gl.glColor4f(0, 1, 0, 1);
        gl.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);
        ByteBuffer pixel = ByteBuffer.allocateDirect(5);
        pixel.position(1);
        if (pixel(gl, 8, 8, pixel) != 0xff00ff00) return;
        int[] textures = new int[2];
        if (!textures(gl, pixel, textures)) return;
        stage = 2;
        try {
            Thread.sleep(5);
        } catch (InterruptedException unexpected) {
            return;
        }
        gl.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4);
        restoredTexture = pixel(gl, 3, 3, pixel);
        gl.glDeleteTextures(1, textures, 0);
        gl.glDisable(GL11.GL_TEXTURE_2D);
        gl.glDisableClientState(GL11.GL_TEXTURE_COORD_ARRAY);
        gl.glClear(GL11.GL_COLOR_BUFFER_BIT | GL11.GL_DEPTH_BUFFER_BIT);
        gl.glEnable(GL11.GL_DEPTH_TEST);
        gl.glVertexPointer(3, GL11.GL_FLOAT, 0, points);
        gl.glColor4f(0, 1, 0, 1);
        gl.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);

        int[] buffers = new int[2];
        gl.glGenBuffers(2, buffers, 0);
        gl.glBindBuffer(GL11.GL_ARRAY_BUFFER, buffers[0]);
        gl.glBufferData(GL11.GL_ARRAY_BUFFER, 36, points, GL11.GL_STATIC_DRAW);
        gl.glVertexPointer(3, GL11.GL_FLOAT, 0, 0);
        gl.glBindBuffer(GL11.GL_ELEMENT_ARRAY_BUFFER, buffers[1]);
        ShortBuffer indices = ShortBuffer.wrap(new short[] {0, 1, 2});
        gl.glBufferData(GL11.GL_ELEMENT_ARRAY_BUFFER, 6, indices, GL11.GL_STATIC_DRAW);
        gl.glPushMatrix();
        gl.glTranslatef(0, 0, 0.5f);
        gl.glColor4f(0, 0, 1, 1);
        gl.glDrawElements(GL11.GL_TRIANGLES, 3, GL11.GL_UNSIGNED_SHORT, 0);
        if (pixel(gl, 8, 8, pixel) != 0xff00ff00) return;
        gl.glPopMatrix();
        gl.glTranslatef(0, 0, -0.5f);
        gl.glDrawElements(GL11.GL_TRIANGLES, 3, GL11.GL_UNSIGNED_SHORT, 0);
        center = pixel(gl, 8, 8, pixel);
        corner = pixel(gl, 0, 15, pixel);
        Image image = Image.createImage(16, 16);
        if (!egl.eglCopyBuffers(display, surface, image)) return;
        image.getRGB(count, 0, 1, 8, 7, 1, 1);
        copied = count[0];
        if (!egl.eglMakeCurrent(display, EGL11.EGL_NO_SURFACE, EGL11.EGL_NO_SURFACE, EGL11.EGL_NO_CONTEXT)
                || !egl.eglDestroySurface(display, surface) || !egl.eglDestroyContext(display, context)
                || !egl.eglTerminate(display)) return;
        stage = 42;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
