// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.egl;

public interface EGL11 extends EGL10 {
    int EGL_CONTEXT_LOST = 0x300e, EGL_BIND_TO_TEXTURE_RGB = 0x3039,
        EGL_BIND_TO_TEXTURE_RGBA = 0x303a, EGL_MIN_SWAP_INTERVAL = 0x303b,
        EGL_MAX_SWAP_INTERVAL = 0x303c, EGL_NO_TEXTURE = 0x305c,
        EGL_TEXTURE_RGB = 0x305d, EGL_TEXTURE_RGBA = 0x305e,
        EGL_TEXTURE_2D = 0x305f, EGL_TEXTURE_FORMAT = 0x3080, EGL_TEXTURE_TARGET = 0x3081,
        EGL_MIPMAP_TEXTURE = 0x3082, EGL_MIPMAP_LEVEL = 0x3083, EGL_BACK_BUFFER = 0x3084;
    boolean eglSwapInterval(EGLDisplay display, int interval);
    boolean eglSurfaceAttrib(EGLDisplay display, EGLSurface surface, int attribute, int value);
    boolean eglBindTexImage(EGLDisplay display, EGLSurface surface, int buffer);
    boolean eglReleaseTexImage(EGLDisplay display, EGLSurface surface, int buffer);
}
