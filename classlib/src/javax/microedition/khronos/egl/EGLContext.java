// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.egl;

import javax.microedition.khronos.opengles.GL;
import javax.microedition.khronos.opengles.KiloxGL;

public class EGLContext {
    private static KiloxEGL egl;
    final EGLDisplay display;
    final EGLConfig config;
    final KiloxGL gl;
    final int generation;
    Thread owner;
    EGLSurface read;
    EGLSurface draw;
    boolean destroyed;

    EGLContext(EGLDisplay display, EGLConfig config, KiloxGL gl) {
        this.display = display;
        this.config = config;
        this.gl = gl;
        generation = display == null ? 0 : display.generation;
    }

    public static synchronized EGL getEGL() {
        if (egl == null) egl = new KiloxEGL();
        return egl;
    }

    public GL getGL() { return gl; }
}
