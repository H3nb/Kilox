// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.egl;

public interface EGL10 extends EGL {
    Object EGL_DEFAULT_DISPLAY = new Object();
    EGLDisplay EGL_NO_DISPLAY = new EGLDisplay();
    EGLContext EGL_NO_CONTEXT = new EGLContext(null, null, null);
    EGLSurface EGL_NO_SURFACE = new EGLSurface(null, null, null, 0, 0);
    int EGL_SUCCESS = 0x3000, EGL_NOT_INITIALIZED = 0x3001, EGL_BAD_ACCESS = 0x3002,
        EGL_BAD_ALLOC = 0x3003, EGL_BAD_ATTRIBUTE = 0x3004, EGL_BAD_CONFIG = 0x3005,
        EGL_BAD_CONTEXT = 0x3006, EGL_BAD_CURRENT_SURFACE = 0x3007, EGL_BAD_DISPLAY = 0x3008,
        EGL_BAD_MATCH = 0x3009, EGL_BAD_NATIVE_PIXMAP = 0x300a, EGL_BAD_NATIVE_WINDOW = 0x300b,
        EGL_BAD_PARAMETER = 0x300c, EGL_BAD_SURFACE = 0x300d;
    int EGL_DONT_CARE = -1, EGL_BUFFER_SIZE = 0x3020, EGL_ALPHA_SIZE = 0x3021,
        EGL_BLUE_SIZE = 0x3022, EGL_GREEN_SIZE = 0x3023, EGL_RED_SIZE = 0x3024,
        EGL_DEPTH_SIZE = 0x3025, EGL_STENCIL_SIZE = 0x3026, EGL_CONFIG_CAVEAT = 0x3027,
        EGL_CONFIG_ID = 0x3028, EGL_LEVEL = 0x3029, EGL_MAX_PBUFFER_HEIGHT = 0x302a,
        EGL_MAX_PBUFFER_PIXELS = 0x302b, EGL_MAX_PBUFFER_WIDTH = 0x302c,
        EGL_NATIVE_RENDERABLE = 0x302d, EGL_NATIVE_VISUAL_ID = 0x302e, EGL_NATIVE_VISUAL_TYPE = 0x302f,
        EGL_SAMPLES = 0x3031, EGL_SAMPLE_BUFFERS = 0x3032, EGL_SURFACE_TYPE = 0x3033,
        EGL_TRANSPARENT_TYPE = 0x3034, EGL_TRANSPARENT_BLUE_VALUE = 0x3035,
        EGL_TRANSPARENT_GREEN_VALUE = 0x3036, EGL_TRANSPARENT_RED_VALUE = 0x3037,
        EGL_NONE = 0x3038, EGL_SLOW_CONFIG = 0x3050, EGL_NON_CONFORMANT_CONFIG = 0x3051,
        EGL_TRANSPARENT_RGB = 0x3052, EGL_VENDOR = 0x3053, EGL_VERSION = 0x3054,
        EGL_EXTENSIONS = 0x3055, EGL_HEIGHT = 0x3056, EGL_WIDTH = 0x3057,
        EGL_LARGEST_PBUFFER = 0x3058, EGL_DRAW = 0x3059, EGL_READ = 0x305a,
        EGL_CORE_NATIVE_ENGINE = 0x305b;
    int EGL_PBUFFER_BIT = 1, EGL_PIXMAP_BIT = 2, EGL_WINDOW_BIT = 4;

    int eglGetError();
    EGLDisplay eglGetDisplay(Object nativeDisplay);
    boolean eglInitialize(EGLDisplay display, int[] version);
    boolean eglTerminate(EGLDisplay display);
    String eglQueryString(EGLDisplay display, int name);
    boolean eglGetConfigs(EGLDisplay display, EGLConfig[] configs, int size, int[] count);
    boolean eglChooseConfig(EGLDisplay display, int[] attributes, EGLConfig[] configs, int size, int[] count);
    boolean eglGetConfigAttrib(EGLDisplay display, EGLConfig config, int attribute, int[] value);
    EGLSurface eglCreateWindowSurface(EGLDisplay display, EGLConfig config, Object window, int[] attributes);
    EGLSurface eglCreatePixmapSurface(EGLDisplay display, EGLConfig config, Object pixmap, int[] attributes);
    EGLSurface eglCreatePbufferSurface(EGLDisplay display, EGLConfig config, int[] attributes);
    boolean eglDestroySurface(EGLDisplay display, EGLSurface surface);
    boolean eglQuerySurface(EGLDisplay display, EGLSurface surface, int attribute, int[] value);
    EGLContext eglCreateContext(EGLDisplay display, EGLConfig config, EGLContext share, int[] attributes);
    boolean eglDestroyContext(EGLDisplay display, EGLContext context);
    boolean eglMakeCurrent(EGLDisplay display, EGLSurface draw, EGLSurface read, EGLContext context);
    EGLContext eglGetCurrentContext();
    EGLSurface eglGetCurrentSurface(int readdraw);
    EGLDisplay eglGetCurrentDisplay();
    boolean eglQueryContext(EGLDisplay display, EGLContext context, int attribute, int[] value);
    boolean eglWaitGL();
    boolean eglWaitNative(int engine, Object target);
    boolean eglSwapBuffers(EGLDisplay display, EGLSurface surface);
    boolean eglCopyBuffers(EGLDisplay display, EGLSurface surface, Object pixmap);
}
