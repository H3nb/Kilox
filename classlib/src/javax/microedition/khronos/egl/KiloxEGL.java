// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.egl;

import java.util.Hashtable;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.khronos.opengles.KiloxGL;

/** Logical EGL objects and current bindings owned by the VM heap. */
final class KiloxEGL implements EGL11 {
    private final EGLDisplay display = new EGLDisplay();
    private final EGLConfig config = new EGLConfig();
    private final Hashtable currents = new Hashtable();
    private final Hashtable errors = new Hashtable();
    private static final int MAX_DIMENSION = 1024;

    private boolean error(int value) {
        errors.put(Thread.currentThread(), new Integer(value));
        return false;
    }

    public synchronized int eglGetError() {
        Integer value = (Integer) errors.remove(Thread.currentThread());
        return value == null ? EGL_SUCCESS : value.intValue();
    }

    public EGLDisplay eglGetDisplay(Object nativeDisplay) {
        if (nativeDisplay == null) throw new IllegalArgumentException();
        if (nativeDisplay == EGL_DEFAULT_DISPLAY) return display;
        error(EGL_BAD_PARAMETER);
        return EGL_NO_DISPLAY;
    }

    private boolean displayReady(EGLDisplay candidate) {
        if (candidate == null) throw new IllegalArgumentException();
        if (candidate != display) return error(EGL_BAD_DISPLAY);
        return display.initialized || error(EGL_NOT_INITIALIZED);
    }

    public synchronized boolean eglInitialize(EGLDisplay candidate, int[] version) {
        if (candidate == null || (version != null && version.length < 2)) throw new IllegalArgumentException();
        if (candidate != display) return error(EGL_BAD_DISPLAY);
        display.initialized = true;
        if (version != null) { version[0] = 1; version[1] = 1; }
        return true;
    }

    public synchronized boolean eglTerminate(EGLDisplay candidate) {
        if (candidate == null) throw new IllegalArgumentException();
        if (candidate != display) return error(EGL_BAD_DISPLAY);
        if (!display.initialized) return true;
        display.initialized = false;
        display.generation++;
        return true;
    }

    public String eglQueryString(EGLDisplay candidate, int name) {
        if (!displayReady(candidate)) return null;
        switch (name) {
            case EGL_VENDOR: return "Kilox";
            case EGL_VERSION: return "1.1 Kilox";
            case EGL_EXTENSIONS: return "";
            default: error(EGL_BAD_PARAMETER); return null;
        }
    }

    private static void checkAttributes(int[] attrs) {
        if (attrs == null) return;
        for (int i = 0; i < attrs.length; i += 2) {
            if (attrs[i] == EGL_NONE) return;
        }
        throw new IllegalArgumentException();
    }

    private int attribute(int name) {
        switch (name) {
            case EGL_RED_SIZE: case EGL_GREEN_SIZE: case EGL_BLUE_SIZE: case EGL_ALPHA_SIZE: return 8;
            case EGL_BUFFER_SIZE: case EGL_DEPTH_SIZE: return 32;
            case EGL_LEVEL: case EGL_STENCIL_SIZE: case EGL_SAMPLES: case EGL_SAMPLE_BUFFERS:
            case EGL_NATIVE_VISUAL_ID: case EGL_NATIVE_RENDERABLE: case EGL_BIND_TO_TEXTURE_RGB:
            case EGL_BIND_TO_TEXTURE_RGBA: case EGL_MIN_SWAP_INTERVAL: return 0;
            case EGL_CONFIG_ID: case EGL_MAX_SWAP_INTERVAL: return 1;
            case EGL_NATIVE_VISUAL_TYPE: case EGL_TRANSPARENT_TYPE: return EGL_NONE;
            case EGL_CONFIG_CAVEAT: return EGL_NON_CONFORMANT_CONFIG;
            case EGL_SURFACE_TYPE: return EGL_WINDOW_BIT | EGL_PIXMAP_BIT | EGL_PBUFFER_BIT;
            case EGL_MAX_PBUFFER_WIDTH: case EGL_MAX_PBUFFER_HEIGHT: return MAX_DIMENSION;
            case EGL_MAX_PBUFFER_PIXELS: return nativeMaxPixels();
            default: return -1;
        }
    }

    private static void output(Object[] values, int size, int[] count) {
        if (size < 0 || (values != null && size > values.length) || (count != null && count.length == 0)) {
            throw new IllegalArgumentException();
        }
    }

    private boolean configResult(EGLConfig[] configs, int size, int[] count, boolean matches) {
        if (configs != null && size != 0 && matches) configs[0] = config;
        if (count != null) count[0] = matches && (configs == null || size != 0) ? 1 : 0;
        return true;
    }

    public boolean eglGetConfigs(EGLDisplay candidate, EGLConfig[] configs, int size, int[] count) {
        output(configs, size, count);
        return displayReady(candidate) && configResult(configs, size, count, true);
    }

    public boolean eglChooseConfig(EGLDisplay candidate, int[] attrs, EGLConfig[] configs, int size, int[] count) {
        output(configs, size, count);
        checkAttributes(attrs);
        if (!displayReady(candidate)) return false;
        boolean matches = true;
        if (attrs != null) {
            for (int i = 0; attrs[i] != EGL_NONE; i += 2) {
                int name = attrs[i], want = attrs[i + 1], have = attribute(name);
                if (have < 0) return error(EGL_BAD_ATTRIBUTE);
                if (want == EGL_DONT_CARE) continue;
                if (name == EGL_SURFACE_TYPE) matches &= (have & want) == want;
                else if (name == EGL_BUFFER_SIZE || (name >= EGL_ALPHA_SIZE && name <= EGL_STENCIL_SIZE)
                        || name == EGL_SAMPLES || name == EGL_SAMPLE_BUFFERS) matches &= have >= want;
                else matches &= have == want;
            }
        }
        return configResult(configs, size, count, matches);
    }

    private boolean configReady(EGLDisplay candidate, EGLConfig choice) {
        if (choice == null) throw new IllegalArgumentException();
        return displayReady(candidate) && (choice == config || error(EGL_BAD_CONFIG));
    }

    private static void valueArray(int[] output) {
        if (output == null || output.length == 0) throw new IllegalArgumentException();
    }

    public boolean eglGetConfigAttrib(EGLDisplay candidate, EGLConfig choice, int name, int[] output) {
        valueArray(output);
        if (!configReady(candidate, choice)) return false;
        int value = attribute(name);
        if (value < 0) return error(EGL_BAD_ATTRIBUTE);
        output[0] = value;
        return true;
    }

    public EGLSurface eglCreateWindowSurface(EGLDisplay d, EGLConfig c, Object target, int[] attrs) {
        return createGraphicsSurface(d, c, target, attrs, EGL_WINDOW_BIT);
    }

    public EGLSurface eglCreatePixmapSurface(EGLDisplay d, EGLConfig c, Object target, int[] attrs) {
        return createGraphicsSurface(d, c, target, attrs, EGL_PIXMAP_BIT);
    }

    private EGLSurface createGraphicsSurface(EGLDisplay d, EGLConfig c, Object target, int[] attrs, int kind) {
        checkAttributes(attrs);
        if (!(target instanceof Graphics)) throw new IllegalArgumentException();
        if (!configReady(d, c)) return EGL_NO_SURFACE;
        int[] size = new int[2];
        if (nativeTargetInfo((Graphics) target, size) != kind) throw new IllegalArgumentException();
        if (attrs != null && attrs[0] != EGL_NONE) { error(EGL_BAD_ATTRIBUTE); return EGL_NO_SURFACE; }
        if (!validSize(size[0], size[1])) { error(EGL_BAD_ALLOC); return EGL_NO_SURFACE; }
        return new EGLSurface(d, c, target, size[0], size[1]);
    }

    private static boolean validSize(int width, int height) {
        return width > 0 && height > 0 && width <= MAX_DIMENSION && height <= MAX_DIMENSION
                && width <= nativeMaxPixels() / height;
    }

    public EGLSurface eglCreatePbufferSurface(EGLDisplay d, EGLConfig c, int[] attrs) {
        checkAttributes(attrs);
        if (!configReady(d, c)) return EGL_NO_SURFACE;
        int width = 0, height = 0;
        boolean largest = false;
        if (attrs != null) {
            for (int i = 0; attrs[i] != EGL_NONE; i += 2) {
                switch (attrs[i]) {
                    case EGL_WIDTH: width = attrs[i + 1]; break;
                    case EGL_HEIGHT: height = attrs[i + 1]; break;
                    case EGL_LARGEST_PBUFFER: largest = attrs[i + 1] != 0; break;
                    default: error(EGL_BAD_ATTRIBUTE); return EGL_NO_SURFACE;
                }
            }
        }
        if (width < 0 || height < 0) { error(EGL_BAD_PARAMETER); return EGL_NO_SURFACE; }
        if (largest && width > 0 && height > 0) {
            width = width > MAX_DIMENSION ? MAX_DIMENSION : width;
            height = height > MAX_DIMENSION ? MAX_DIMENSION : height;
            int maxHeight = nativeMaxPixels() / width;
            if (height > maxHeight) height = maxHeight;
        }
        if (!validSize(width, height)) { error(EGL_BAD_ALLOC); return EGL_NO_SURFACE; }
        return new EGLSurface(d, c, Image.createImage(width, height), width, height);
    }

    private boolean surfaceReady(EGLDisplay d, EGLSurface s) {
        if (s == null) throw new IllegalArgumentException();
        return displayReady(d) && (s.display == d && s.generation == d.generation && !s.destroyed
                || error(EGL_BAD_SURFACE));
    }

    private boolean contextReady(EGLDisplay d, EGLContext c) {
        if (c == null) throw new IllegalArgumentException();
        return displayReady(d) && (c.display == d && c.generation == d.generation && !c.destroyed
                || error(EGL_BAD_CONTEXT));
    }

    public synchronized boolean eglDestroySurface(EGLDisplay d, EGLSurface s) {
        if (!surfaceReady(d, s)) return false;
        s.destroyed = true;
        return true;
    }

    public boolean eglQuerySurface(EGLDisplay d, EGLSurface s, int attribute, int[] value) {
        valueArray(value);
        if (!surfaceReady(d, s)) return false;
        switch (attribute) {
            case EGL_WIDTH: value[0] = s.width; break;
            case EGL_HEIGHT: value[0] = s.height; break;
            case EGL_CONFIG_ID: value[0] = 1; break;
            case EGL_TEXTURE_FORMAT: case EGL_TEXTURE_TARGET: value[0] = EGL_NO_TEXTURE; break;
            case EGL_MIPMAP_TEXTURE: case EGL_MIPMAP_LEVEL: value[0] = 0; break;
            default: return error(EGL_BAD_ATTRIBUTE);
        }
        return true;
    }

    public EGLContext eglCreateContext(EGLDisplay d, EGLConfig c, EGLContext share, int[] attrs) {
        if (share == null) throw new IllegalArgumentException();
        checkAttributes(attrs);
        if (!configReady(d, c)) return EGL_NO_CONTEXT;
        if (attrs != null && attrs[0] != EGL_NONE) { error(EGL_BAD_ATTRIBUTE); return EGL_NO_CONTEXT; }
        if (share != EGL_NO_CONTEXT) {
            if (contextReady(d, share)) error(EGL_BAD_MATCH);
            return EGL_NO_CONTEXT;
        }
        return new EGLContext(d, c, new KiloxGL());
    }

    public synchronized boolean eglDestroyContext(EGLDisplay d, EGLContext c) {
        if (!contextReady(d, c)) return false;
        c.destroyed = true;
        return true;
    }

    public synchronized boolean eglMakeCurrent(EGLDisplay d, EGLSurface draw, EGLSurface read, EGLContext c) {
        if (draw == null || read == null || c == null || d == null) throw new IllegalArgumentException();
        if (d != display) return error(EGL_BAD_DISPLAY);
        Thread thread = Thread.currentThread();
        if (c == EGL_NO_CONTEXT) {
            if (draw != EGL_NO_SURFACE || read != EGL_NO_SURFACE) return error(EGL_BAD_MATCH);
            release(thread);
            return true;
        }
        if (!contextReady(d, c) || !surfaceReady(d, draw) || !surfaceReady(d, read)) return false;
        if (c.config != draw.config || c.config != read.config) return error(EGL_BAD_MATCH);
        if ((c.owner != null && c.owner != thread) || (draw.owner != null && draw.owner != thread)
                || (read.owner != null && read.owner != thread)) return error(EGL_BAD_ACCESS);
        release(thread);
        c.owner = thread;
        draw.owner = thread;
        read.owner = thread;
        c.draw = draw;
        c.read = read;
        c.gl.bind(thread, draw.target, draw.depth, draw.width, draw.height, read.target, read.width, read.height);
        currents.put(thread, c);
        return true;
    }

    private void release(Thread thread) {
        EGLContext old = (EGLContext) currents.remove(thread);
        if (old == null) return;
        old.gl.unbind();
        old.draw.owner = null;
        old.read.owner = null;
        old.draw = null;
        old.read = null;
        old.owner = null;
    }

    public EGLContext eglGetCurrentContext() {
        EGLContext context = (EGLContext) currents.get(Thread.currentThread());
        return context == null ? EGL_NO_CONTEXT : context;
    }

    public EGLSurface eglGetCurrentSurface(int readdraw) {
        EGLContext c = eglGetCurrentContext();
        if (readdraw != EGL_READ && readdraw != EGL_DRAW) { error(EGL_BAD_PARAMETER); return EGL_NO_SURFACE; }
        if (c == EGL_NO_CONTEXT) return EGL_NO_SURFACE;
        return readdraw == EGL_READ ? c.read : c.draw;
    }

    public EGLDisplay eglGetCurrentDisplay() {
        EGLContext c = eglGetCurrentContext();
        return c == EGL_NO_CONTEXT ? EGL_NO_DISPLAY : c.display;
    }

    public boolean eglQueryContext(EGLDisplay d, EGLContext c, int attribute, int[] value) {
        valueArray(value);
        if (!contextReady(d, c)) return false;
        if (attribute != EGL_CONFIG_ID) return error(EGL_BAD_ATTRIBUTE);
        value[0] = 1;
        return true;
    }

    public boolean eglWaitGL() {
        EGLContext c = eglGetCurrentContext();
        return c == EGL_NO_CONTEXT || nativeCanDraw(c.draw.target) || error(EGL_BAD_CURRENT_SURFACE);
    }

    public boolean eglWaitNative(int engine, Object target) {
        EGLContext c = eglGetCurrentContext();
        if (engine != EGL_CORE_NATIVE_ENGINE) return error(EGL_BAD_PARAMETER);
        if (c == EGL_NO_CONTEXT) return true;
        if (!(target instanceof Graphics)) throw new IllegalArgumentException();
        return nativeSameTarget(c.draw.target, (Graphics) target) && nativeCanDraw(target)
                || error(EGL_BAD_CURRENT_SURFACE);
    }

    public boolean eglSwapBuffers(EGLDisplay d, EGLSurface s) {
        return surfaceReady(d, s) && (nativeCanDraw(s.target) || error(EGL_BAD_SURFACE));
    }

    public boolean eglCopyBuffers(EGLDisplay d, EGLSurface s, Object pixmap) {
        if (!(pixmap instanceof Image) && !(pixmap instanceof Graphics)) throw new IllegalArgumentException();
        return surfaceReady(d, s) && (nativeCopy(s.target, pixmap, s.width, s.height) || error(EGL_BAD_NATIVE_PIXMAP));
    }

    public boolean eglSwapInterval(EGLDisplay d, int interval) {
        return displayReady(d) && (eglGetCurrentContext() != EGL_NO_CONTEXT || error(EGL_BAD_CONTEXT));
    }

    public boolean eglSurfaceAttrib(EGLDisplay d, EGLSurface s, int attribute, int value) {
        return surfaceReady(d, s) && (attribute == EGL_MIPMAP_LEVEL && value == 0 || error(EGL_BAD_ATTRIBUTE));
    }

    public boolean eglBindTexImage(EGLDisplay d, EGLSurface s, int buffer) {
        return surfaceReady(d, s) && error(buffer == EGL_BACK_BUFFER ? EGL_BAD_MATCH : EGL_BAD_PARAMETER);
    }

    public boolean eglReleaseTexImage(EGLDisplay d, EGLSurface s, int buffer) {
        return surfaceReady(d, s) && error(buffer == EGL_BACK_BUFFER ? EGL_BAD_MATCH : EGL_BAD_PARAMETER);
    }

    private static native int nativeTargetInfo(Graphics target, int[] size);
    private static native int nativeMaxPixels();
    private static native boolean nativeSameTarget(Object current, Graphics candidate);
    private static native boolean nativeCanDraw(Object target);
    private static native boolean nativeCopy(Object src, Object dest, int width, int height);
}
