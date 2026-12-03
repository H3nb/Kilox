// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.FloatBuffer;
import java.nio.IntBuffer;

abstract class GlesState implements GL11 {
    // Transfer layout consumed by the native bridge. Rectangles use GLES bottom-left coordinates.
    final int[] raster = new int[19];
    final float[] transforms = new float[47];
    final float[] lighting = new float[17 + 8 * 16];
    final float[] normal = {0.0f, 0.0f, 1.0f};
    private final GlesMatrix modelview = new GlesMatrix(16);
    private final GlesMatrix projection = new GlesMatrix(2);
    final GlesMatrix[] textureMatrices = {new GlesMatrix(2), new GlesMatrix(2)};
    int activeTexture;
    private GlesMatrix matrix = modelview;
    private final float[] temporary = new float[16];
    private final float[] product = new float[16];
    private int mode = GL_MODELVIEW;
    private int error;
    int packAlignment = 4;
    int unpackAlignment = 4;
    private final int[] query = new int[4];

    GlesState() {
        raster[8] = 2; // depth mask
        raster[9] = GL_LESS;
        raster[10] = GL_BACK;
        raster[11] = GL_CCW;
        raster[12] = GL_SMOOTH;
        raster[13] = GL_ONE;
        raster[14] = GL_ZERO;
        raster[15] = 15; // RGBA write mask
        raster[16] = -1; // current ARGB color
        raster[17] = GL_ALWAYS; // alpha test func
        raster[18] = GL_EXP; // fog mode
        transforms[33] = 1.0f; // depth range far
        transforms[35] = 1.0f; // clear depth
        transforms[38] = 1.0f; // fog density
        transforms[40] = 1.0f; // fog end
        for (int c = 0; c < 3; c++) {
            lighting[c] = 0.2f; // material ambient
            lighting[4 + c] = 0.8f; // diffuse
            lighting[17 + 4 + c] = 1.0f; // light zero diffuse
            lighting[17 + 8 + c] = 1.0f; // light zero specular
        }
        for (int c = 3; c < 16; c += 4) lighting[c] = 1.0f;
        for (int i = 0; i < 8; i++) {
            int at = 17 + i * 16;
            lighting[at + 3] = 1.0f;
            lighting[at + 7] = 1.0f;
            lighting[at + 11] = 1.0f;
            lighting[at + 14] = 1.0f; // directional light toward +Z
        }
    }

    final void fail(int reason) { if (error == GL_NO_ERROR) error = reason; }

    public final int glGetError() {
        int reason = error;
        error = GL_NO_ERROR;
        return reason;
    }

    public final String glGetString(int name) {
        switch (name) {
            case GL_VENDOR: return "Kilox";
            case GL_RENDERER: return "Kilox fixed-function renderer";
            case GL_VERSION: return "OpenGL ES-CM 1.1 Kilox";
            case GL_EXTENSIONS: return "";
            default: fail(GL_INVALID_ENUM); return null;
        }
    }

    final void initialViewport(int width, int height) {
        glViewport(0, 0, width, height);
        glScissor(0, 0, width, height);
    }

    private void rectangle(int slot, int x, int y, int w, int h) {
        if (w < 0 || h < 0) { fail(GL_INVALID_VALUE); return; }
        raster[slot] = x;
        raster[slot + 1] = y;
        raster[slot + 2] = w;
        raster[slot + 3] = h;
    }

    private static final int MAX_VIEWPORT_DIMENSION = 1024;

    public final void glViewport(int x, int y, int w, int h) {
        rectangle(0, x, y, Math.min(w, MAX_VIEWPORT_DIMENSION), Math.min(h, MAX_VIEWPORT_DIMENSION));
    }
    public final void glScissor(int x, int y, int w, int h) { rectangle(4, x, y, w, h); }

    static float fixed(int value) { return value / 65536.0f; }
    static float clamp(float value) { return value > 1 ? 1 : value > 0 ? value : 0; }
    static int colorByte(float value) { return (int) (clamp(value) * 255 + 0.5f); }
    private static int argb(float r, float g, float b, float a) {
        return colorByte(a) << 24 | colorByte(r) << 16 | colorByte(g) << 8 | colorByte(b);
    }

    public final void glColor4f(float r, float g, float b, float a) { raster[16] = argb(r, g, b, a); }
    public final void glColor4x(int r, int g, int b, int a) { glColor4f(fixed(r), fixed(g), fixed(b), fixed(a)); }
    int clearColor;
    public final void glClearColor(float r, float g, float b, float a) { clearColor = argb(r, g, b, a); }
    public final void glClearColorx(int r, int g, int b, int a) { glClearColor(fixed(r), fixed(g), fixed(b), fixed(a)); }
    public final void glClearDepthf(float depth) { transforms[35] = clamp(depth); }
    public final void glClearDepthx(int depth) { glClearDepthf(fixed(depth)); }
    public final void glColorMask(boolean r, boolean g, boolean b, boolean a) {
        raster[15] = (r ? 1 : 0) | (g ? 2 : 0) | (b ? 4 : 0) | (a ? 8 : 0);
    }
    private void flag(int mask, boolean enable) {
        raster[8] = enable ? raster[8] | mask : raster[8] & ~mask;
    }
    public final void glDepthMask(boolean enable) { flag(2, enable); }
    public final void glDepthRangef(float near, float far) {
        transforms[32] = clamp(near);
        transforms[33] = clamp(far);
    }
    public final void glDepthRangex(int near, int far) { glDepthRangef(fixed(near), fixed(far)); }

    public final void glDepthFunc(int f) {
        if (f < GL_NEVER || f > GL_ALWAYS) { fail(GL_INVALID_ENUM); return; }
        raster[9] = f;
    }
    public final void glAlphaFunc(int f, float ref) {
        if (f < GL_NEVER || f > GL_ALWAYS) { fail(GL_INVALID_ENUM); return; }
        raster[17] = f;
        transforms[37] = clamp(ref);
    }
    public final void glAlphaFuncx(int f, int ref) { glAlphaFunc(f, fixed(ref)); }
    public final void glFogf(int name, float param) {
        switch (name) {
            case GL_FOG_MODE:
                int m = (int) param;
                if (m != GL_LINEAR && m != GL_EXP && m != GL_EXP2) { fail(GL_INVALID_ENUM); return; }
                raster[18] = m;
                break;
            case GL_FOG_DENSITY:
                if (param < 0.0f) { fail(GL_INVALID_VALUE); return; }
                transforms[38] = param;
                break;
            case GL_FOG_START: transforms[39] = param; break;
            case GL_FOG_END: transforms[40] = param; break;
            default: fail(GL_INVALID_ENUM);
        }
    }
    public final void glFogx(int name, int param) {
        if (name == GL_FOG_MODE) glFogf(name, param);
        else glFogf(name, fixed(param));
    }
    public final void glFogfv(int name, float[] params, int offset) {
        if (name == GL_FOG_COLOR) {
            range(params, offset, 4);
            for (int i = 0; i < 4; i++) transforms[41 + i] = clamp(params[offset + i]);
            return;
        }
        range(params, offset, 1);
        glFogf(name, params[offset]);
    }
    public final void glFogfv(int name, FloatBuffer params) {
        if (name == GL_FOG_COLOR) {
            read(params, 4);
            for (int i = 0; i < 4; i++) transforms[41 + i] = clamp(temporary[i]);
            return;
        }
        read(params, 1);
        glFogf(name, temporary[0]);
    }
    public final void glFogxv(int name, int[] params, int offset) {
        if (params == null || offset < 0 || offset > params.length) throw new IllegalArgumentException();
        if (name == GL_FOG_COLOR) {
            require(params.length - offset, 4);
            for (int i = 0; i < 4; i++) transforms[41 + i] = clamp(fixed(params[offset + i]));
            return;
        }
        require(params.length - offset, 1);
        glFogx(name, params[offset]);
    }
    public final void glFogxv(int name, IntBuffer params) {
        if (params == null) throw new IllegalArgumentException();
        if (name == GL_FOG_COLOR) {
            require(params.remaining(), 4);
            int p = params.position();
            for (int i = 0; i < 4; i++) transforms[41 + i] = clamp(fixed(params.get(p + i)));
            return;
        }
        require(params.remaining(), 1);
        glFogx(name, params.get(params.position()));
    }
    public final void glPolygonOffset(float factor, float units) {
        transforms[45] = factor;
        transforms[46] = units;
    }
    public final void glPolygonOffsetx(int factor, int units) {
        glPolygonOffset(fixed(factor), fixed(units));
    }
    public final void glCullFace(int f) {
        if (f != GL_FRONT && f != GL_BACK && f != GL_FRONT_AND_BACK) { fail(GL_INVALID_ENUM); return; }
        raster[10] = f;
    }
    public final void glFrontFace(int f) {
        if (f != GL_CW && f != GL_CCW) { fail(GL_INVALID_ENUM); return; }
        raster[11] = f;
    }
    public final void glShadeModel(int f) {
        if (f != GL_FLAT && f != GL_SMOOTH) { fail(GL_INVALID_ENUM); return; }
        raster[12] = f;
    }
    private static boolean blendFactor(int f) {
        return f == GL_ZERO || f == GL_ONE || f >= GL_SRC_COLOR && f <= GL_SRC_ALPHA_SATURATE;
    }
    public final void glBlendFunc(int s, int d) {
        if (!blendFactor(s) || !blendFactor(d)
                || s == GL_SRC_COLOR || s == GL_ONE_MINUS_SRC_COLOR
                || d == GL_DST_COLOR || d == GL_ONE_MINUS_DST_COLOR || d == GL_SRC_ALPHA_SATURATE) {
            fail(GL_INVALID_ENUM);
            return;
        }
        raster[13] = s;
        raster[14] = d;
    }
    private void capability(int cap, boolean enable) {
        switch (cap) {
            case GL_DEPTH_TEST: flag(1, enable); break;
            case GL_CULL_FACE: flag(4, enable); break;
            case GL_SCISSOR_TEST: flag(8, enable); break;
            case GL_BLEND: flag(16, enable); break;
            case GL_LIGHTING: flag(32, enable); break;
            case GL_NORMALIZE: flag(64, enable); break;
            case GL_COLOR_MATERIAL: flag(128, enable); break;
            case GL_ALPHA_TEST: flag(1 << 16, enable); break;
            case GL_FOG: flag(1 << 17, enable); break;
            case GL_POLYGON_OFFSET_FILL: flag(1 << 18, enable); break;
            case GL_DITHER: break; // The framebuffer has eight bits per channel.
            case GL_TEXTURE_2D: enableTexture(enable); break;
            default:
                if (cap < GL_LIGHT0 || cap > GL_LIGHT7) fail(GL_INVALID_ENUM);
                else flag(1 << (8 + cap - GL_LIGHT0), enable);
        }
    }
    public final void glEnable(int cap) { capability(cap, true); }
    public final void glDisable(int cap) { capability(cap, false); }
    public final void glHint(int target, int mode) {
        if (target != GL_PERSPECTIVE_CORRECTION_HINT && target != GL_POINT_SMOOTH_HINT
                && target != GL_LINE_SMOOTH_HINT && target != GL_FOG_HINT
                || mode != GL_DONT_CARE && mode != GL_FASTEST && mode != GL_NICEST) fail(GL_INVALID_ENUM);
    }

    public final void glPixelStorei(int name, int value) {
        if (name != GL_PACK_ALIGNMENT && name != GL_UNPACK_ALIGNMENT) { fail(GL_INVALID_ENUM); return; }
        if (value != 1 && value != 2 && value != 4 && value != 8) { fail(GL_INVALID_VALUE); return; }
        if (name == GL_PACK_ALIGNMENT) packAlignment = value;
        else unpackAlignment = value;
    }

    abstract int bufferBinding(int target);
    abstract void enableTexture(boolean enabled);
    abstract int textureBinding();
    abstract int clientTexture();

    private int query(int name) {
        switch (name) {
            case GL_VIEWPORT: System.arraycopy(raster, 0, query, 0, 4); return 4;
            case GL_SCISSOR_BOX: System.arraycopy(raster, 4, query, 0, 4); return 4;
            case GL_MAX_VIEWPORT_DIMS: query[0] = MAX_VIEWPORT_DIMENSION; query[1] = MAX_VIEWPORT_DIMENSION; return 2;
            case GL_MAX_LIGHTS: query[0] = 8; break;
            case GL_MATRIX_MODE: query[0] = mode; break;
            case GL_PACK_ALIGNMENT: query[0] = packAlignment; break;
            case GL_UNPACK_ALIGNMENT: query[0] = unpackAlignment; break;
            case GL_MAX_TEXTURE_SIZE: query[0] = GlesTexture.MAX_SIZE; break;
            case GL_MAX_TEXTURE_UNITS: query[0] = textureMatrices.length; break;
            case GL_TEXTURE_BINDING_2D: query[0] = textureBinding(); break;
            case GL_ACTIVE_TEXTURE: query[0] = GL_TEXTURE0 + activeTexture; break;
            case GL_CLIENT_ACTIVE_TEXTURE: query[0] = GL_TEXTURE0 + clientTexture(); break;
            case GL_DEPTH_BITS: query[0] = 32; break;
            case GL_STENCIL_BITS: query[0] = 0; break;
            case GL_RED_BITS: case GL_GREEN_BITS: case GL_BLUE_BITS: case GL_ALPHA_BITS: query[0] = 8; break;
            case GL_ARRAY_BUFFER_BINDING: query[0] = bufferBinding(GL_ARRAY_BUFFER); break;
            case GL_ELEMENT_ARRAY_BUFFER_BINDING: query[0] = bufferBinding(GL_ELEMENT_ARRAY_BUFFER); break;
            default: fail(GL_INVALID_ENUM); return 0;
        }
        return 1;
    }
    public final void glGetIntegerv(int name, int[] values, int offset) {
        if (values == null || offset < 0 || offset > values.length) throw new IllegalArgumentException();
        int n = query(name);
        require(values.length - offset, n);
        System.arraycopy(query, 0, values, offset, n);
    }
    public final void glGetIntegerv(int name, IntBuffer values) {
        if (values == null) throw new IllegalArgumentException();
        int n = query(name);
        require(values.remaining(), n);
        for (int i = 0; i < n; i++) values.put(values.position() + i, query[i]);
    }

    static void require(int available, int count) {
        if (count < 0 || count > available) throw new IllegalArgumentException();
    }
    static void range(float[] values, int offset, int count) {
        if (values == null || offset < 0 || offset > values.length) throw new IllegalArgumentException();
        require(values.length - offset, count);
    }

    public final void glMatrixMode(int mode) {
        switch (mode) {
            case GL_MODELVIEW: matrix = modelview; break;
            case GL_PROJECTION: matrix = projection; break;
            case GL_TEXTURE: matrix = textureMatrices[activeTexture]; break;
            default: fail(GL_INVALID_ENUM); return;
        }
        this.mode = mode;
    }

    final void selectTexture(int unit) {
        activeTexture = unit;
        if (mode == GL_TEXTURE) matrix = textureMatrices[unit];
    }

    final void prepareMatrices() { projection.copy(transforms, 0); modelview.copy(transforms, 16); }

    public final void glLoadIdentity() { matrix.identity(); }
    public final void glPushMatrix() { if (!matrix.push()) fail(GL_STACK_OVERFLOW); }
    public final void glPopMatrix() { if (!matrix.pop()) fail(GL_STACK_UNDERFLOW); }
    public final void glLoadMatrixf(float[] a, int offset) { range(a, offset, 16); matrix.load(a, offset); }
    public final void glMultMatrixf(float[] a, int offset) { range(a, offset, 16); matrix.multiply(a, offset, product); }
    private void read(FloatBuffer a, int count) {
        if (a == null) throw new IllegalArgumentException();
        require(a.remaining(), count);
        for (int i = 0; i < count; i++) temporary[i] = a.get(a.position() + i);
    }
    private void read(IntBuffer a) {
        if (a == null) throw new IllegalArgumentException();
        require(a.remaining(), 16);
        for (int i = 0; i < 16; i++) temporary[i] = fixed(a.get(a.position() + i));
    }
    private void read(int[] a, int offset) {
        if (a == null || offset < 0 || offset > a.length) throw new IllegalArgumentException();
        require(a.length - offset, 16);
        for (int i = 0; i < 16; i++) temporary[i] = fixed(a[offset + i]);
    }
    public final void glLoadMatrixf(FloatBuffer a) { read(a, 16); matrix.load(temporary, 0); }
    public final void glMultMatrixf(FloatBuffer a) { read(a, 16); multiply(); }
    public final void glLoadMatrixx(int[] a, int offset) { read(a, offset); matrix.load(temporary, 0); }
    public final void glMultMatrixx(int[] a, int offset) { read(a, offset); multiply(); }
    public final void glLoadMatrixx(IntBuffer a) { read(a); matrix.load(temporary, 0); }
    public final void glMultMatrixx(IntBuffer a) { read(a); multiply(); }
    private void multiply() { matrix.multiply(temporary, 0, product); }
    private void identity() { GlesMatrix.identity(temporary, 0); }
    public final void glTranslatef(float x, float y, float z) {
        identity();
        temporary[12] = x; temporary[13] = y; temporary[14] = z;
        multiply();
    }
    public final void glTranslatex(int x, int y, int z) { glTranslatef(fixed(x), fixed(y), fixed(z)); }
    public final void glScalef(float x, float y, float z) {
        identity();
        temporary[0] = x; temporary[5] = y; temporary[10] = z;
        multiply();
    }
    public final void glScalex(int x, int y, int z) { glScalef(fixed(x), fixed(y), fixed(z)); }
    public final void glRotatef(float a, float x, float y, float z) {
        double length = Math.sqrt((double) x * x + (double) y * y + (double) z * z);
        if (length == 0) return;
        x = (float) (x / length); y = (float) (y / length); z = (float) (z / length);
        double radians = a * (Math.PI / 180);
        float c = (float) Math.cos(radians), s = (float) Math.sin(radians), t = 1 - c;
        identity();
        temporary[0] = x*x*t+c; temporary[4] = x*y*t-z*s; temporary[8] = x*z*t+y*s;
        temporary[1] = x*y*t+z*s; temporary[5] = y*y*t+c; temporary[9] = y*z*t-x*s;
        temporary[2] = x*z*t-y*s; temporary[6] = y*z*t+x*s; temporary[10] = z*z*t+c;
        multiply();
    }
    public final void glRotatex(int a, int x, int y, int z) { glRotatef(fixed(a), fixed(x), fixed(y), fixed(z)); }

    public final void glFrustumf(float l, float r, float b, float t, float n, float f) {
        if (l == r || b == t || n == f || n <= 0 || f <= 0) { fail(GL_INVALID_VALUE); return; }
        identity();
        temporary[0] = 2*n/(r-l); temporary[5] = 2*n/(t-b);
        temporary[8] = (r+l)/(r-l); temporary[9] = (t+b)/(t-b);
        temporary[10] = -(f+n)/(f-n); temporary[11] = -1;
        temporary[14] = -2*f*n/(f-n); temporary[15] = 0;
        multiply();
    }
    public final void glFrustumx(int l,int r,int b,int t,int n,int f) {
        glFrustumf(fixed(l),fixed(r),fixed(b),fixed(t),fixed(n),fixed(f));
    }
    public final void glOrthof(float l,float r,float b,float t,float n,float f) {
        if (l == r || b == t || n == f) { fail(GL_INVALID_VALUE); return; }
        identity();
        temporary[0] = 2/(r-l); temporary[5] = 2/(t-b); temporary[10] = -2/(f-n);
        temporary[12] = -(r+l)/(r-l); temporary[13] = -(t+b)/(t-b); temporary[14] = -(f+n)/(f-n);
        multiply();
    }
    public final void glOrthox(int l,int r,int b,int t,int n,int f) {
        glOrthof(fixed(l),fixed(r),fixed(b),fixed(t),fixed(n),fixed(f));
    }

    public final void glLightfv(int light,int name,FloatBuffer values) {
        read(values, 4);
        glLightfv(light,name,temporary,0);
    }
    public final void glLightfv(int light,int name,float[] values,int offset) {
        if (light < GL_LIGHT0 || light > GL_LIGHT7 || name < GL_AMBIENT || name > GL_POSITION) {
            fail(GL_INVALID_ENUM); return;
        }
        range(values, offset, 4);
        int dest = 17 + (light - GL_LIGHT0) * 16 + (name - GL_AMBIENT) * 4;
        if (name == GL_POSITION) modelview.transform(values, offset, lighting, dest);
        else System.arraycopy(values, offset, lighting, dest, 4);
    }
    public final void glMaterialfv(int face,int name,FloatBuffer values) {
        read(values, name == GL_SHININESS ? 1 : 4);
        glMaterialfv(face,name,temporary,0);
    }
    public final void glMaterialfv(int face,int name,float[] values,int offset) {
        if (face != GL_FRONT_AND_BACK) { fail(GL_INVALID_ENUM); return; }
        range(values, offset, name == GL_SHININESS ? 1 : 4);
        switch (name) {
            case GL_AMBIENT_AND_DIFFUSE:
                System.arraycopy(values, offset, lighting, 0, 4);
                System.arraycopy(values, offset, lighting, 4, 4); break;
            case GL_AMBIENT: case GL_DIFFUSE: case GL_SPECULAR:
                System.arraycopy(values, offset, lighting, (name - GL_AMBIENT) * 4, 4); break;
            case GL_EMISSION: System.arraycopy(values, offset, lighting, 12, 4); break;
            case GL_SHININESS: glMaterialf(face,name,values[offset]); break;
            default: fail(GL_INVALID_ENUM);
        }
    }
    public final void glMaterialf(int face,int name,float value) {
        if (face != GL_FRONT_AND_BACK || name != GL_SHININESS) { fail(GL_INVALID_ENUM); return; }
        if (value < 0 || value > 128) { fail(GL_INVALID_VALUE); return; }
        lighting[16] = value;
    }
    public final void glNormal3f(float x,float y,float z) { normal[0] = x; normal[1] = y; normal[2] = z; }
    public final void glNormal3x(int x,int y,int z) { glNormal3f(fixed(x),fixed(y),fixed(z)); }
    // Calls execute synchronously in the software renderer.
    public final void glFlush() {}
    public final void glFinish() {}
}
