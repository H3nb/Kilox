// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.egl;

public class EGLSurface {
    final EGLDisplay display;
    final EGLConfig config;
    final Object target;
    final int width;
    final int height;
    final int generation;
    final float[] depth;
    Thread owner;
    boolean destroyed;

    EGLSurface(EGLDisplay display, EGLConfig config, Object target, int width, int height) {
        this.display = display;
        this.config = config;
        this.target = target;
        this.width = width;
        this.height = height;
        generation = display == null ? 0 : display.generation;
        depth = display == null ? null : new float[width * height];
        if (depth != null) {
            for (int i = 0; i < depth.length; i++) depth[i] = 1.0f;
        }
    }
}
