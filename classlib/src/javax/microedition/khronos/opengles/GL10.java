// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.Buffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;

public interface GL10 extends GL {
    int GL_FALSE=0, GL_TRUE=1, GL_NO_ERROR=0, GL_INVALID_ENUM=0x500, GL_INVALID_VALUE=0x501,
        GL_INVALID_OPERATION=0x502, GL_STACK_OVERFLOW=0x503, GL_STACK_UNDERFLOW=0x504, GL_OUT_OF_MEMORY=0x505;
    int GL_POINTS=0, GL_LINES=1, GL_LINE_LOOP=2, GL_LINE_STRIP=3, GL_TRIANGLES=4, GL_TRIANGLE_STRIP=5, GL_TRIANGLE_FAN=6;
    int GL_BYTE=0x1400, GL_UNSIGNED_BYTE=0x1401, GL_SHORT=0x1402, GL_UNSIGNED_SHORT=0x1403,
        GL_FLOAT=0x1406, GL_FIXED=0x140c, GL_RGBA=0x1908, GL_RGB=0x1907;
    int GL_COLOR_BUFFER_BIT=0x4000, GL_DEPTH_BUFFER_BIT=0x100, GL_STENCIL_BUFFER_BIT=0x400;
    int GL_MODELVIEW=0x1700, GL_PROJECTION=0x1701, GL_TEXTURE=0x1702;
    int GL_VERTEX_ARRAY=0x8074, GL_NORMAL_ARRAY=0x8075, GL_COLOR_ARRAY=0x8076, GL_TEXTURE_COORD_ARRAY=0x8078;
    int GL_CULL_FACE=0xb44, GL_DEPTH_TEST=0xb71, GL_SCISSOR_TEST=0xc11, GL_BLEND=0xbe2,
        GL_ALPHA_TEST=0xbc0, GL_FOG=0xb60, GL_POLYGON_OFFSET_FILL=0x8037,
        GL_LIGHTING=0xb50, GL_NORMALIZE=0xba1, GL_COLOR_MATERIAL=0xb57, GL_DITHER=0xbd0;
    int GL_FOG_DENSITY=0xb62, GL_FOG_START=0xb63, GL_FOG_END=0xb64, GL_FOG_MODE=0xb65,
        GL_FOG_COLOR=0xb66, GL_EXP=0x800, GL_EXP2=0x801;
    int GL_FRONT=0x404, GL_BACK=0x405, GL_FRONT_AND_BACK=0x408, GL_CW=0x900, GL_CCW=0x901,
        GL_FLAT=0x1d00, GL_SMOOTH=0x1d01;
    int GL_NEVER=0x200, GL_LESS=0x201, GL_EQUAL=0x202, GL_LEQUAL=0x203, GL_GREATER=0x204,
        GL_NOTEQUAL=0x205, GL_GEQUAL=0x206, GL_ALWAYS=0x207;
    int GL_ZERO=0, GL_ONE=1, GL_SRC_COLOR=0x300, GL_ONE_MINUS_SRC_COLOR=0x301,
        GL_SRC_ALPHA=0x302, GL_ONE_MINUS_SRC_ALPHA=0x303, GL_DST_ALPHA=0x304,
        GL_ONE_MINUS_DST_ALPHA=0x305, GL_DST_COLOR=0x306, GL_ONE_MINUS_DST_COLOR=0x307, GL_SRC_ALPHA_SATURATE=0x308;
    int GL_LIGHT0=0x4000, GL_LIGHT1=0x4001, GL_LIGHT2=0x4002, GL_LIGHT3=0x4003, GL_LIGHT4=0x4004,
        GL_LIGHT5=0x4005, GL_LIGHT6=0x4006, GL_LIGHT7=0x4007;
    int GL_AMBIENT=0x1200, GL_DIFFUSE=0x1201, GL_SPECULAR=0x1202, GL_POSITION=0x1203,
        GL_EMISSION=0x1600, GL_SHININESS=0x1601, GL_AMBIENT_AND_DIFFUSE=0x1602;
    int GL_VENDOR=0x1f00, GL_RENDERER=0x1f01, GL_VERSION=0x1f02, GL_EXTENSIONS=0x1f03;
    int GL_VIEWPORT=0xba2, GL_MAX_VIEWPORT_DIMS=0xd3a, GL_MAX_LIGHTS=0xd31, GL_DEPTH_BITS=0xd56,
        GL_RED_BITS=0xd52, GL_GREEN_BITS=0xd53, GL_BLUE_BITS=0xd54, GL_ALPHA_BITS=0xd55, GL_STENCIL_BITS=0xd57,
        GL_MATRIX_MODE=0xba0, GL_SCISSOR_BOX=0xc10, GL_PACK_ALIGNMENT=0xd05, GL_UNPACK_ALIGNMENT=0xcf5;
    int GL_DONT_CARE=0x1100, GL_FASTEST=0x1101, GL_NICEST=0x1102, GL_PERSPECTIVE_CORRECTION_HINT=0xc50,
        GL_POINT_SMOOTH_HINT=0xc51, GL_LINE_SMOOTH_HINT=0xc52, GL_FOG_HINT=0xc54;
    int GL_TEXTURE_2D=0xde1, GL_TEXTURE_BINDING_2D=0x8069, GL_MAX_TEXTURE_SIZE=0xd33,
        GL_TEXTURE0=0x84c0, GL_TEXTURE1=0x84c1, GL_ACTIVE_TEXTURE=0x84e0,
        GL_CLIENT_ACTIVE_TEXTURE=0x84e1, GL_MAX_TEXTURE_UNITS=0x84e2;
    int GL_ALPHA=0x1906, GL_LUMINANCE=0x1909, GL_LUMINANCE_ALPHA=0x190a,
        GL_UNSIGNED_SHORT_4_4_4_4=0x8033, GL_UNSIGNED_SHORT_5_5_5_1=0x8034, GL_UNSIGNED_SHORT_5_6_5=0x8363;
    int GL_TEXTURE_MAG_FILTER=0x2800, GL_TEXTURE_MIN_FILTER=0x2801, GL_TEXTURE_WRAP_S=0x2802,
        GL_TEXTURE_WRAP_T=0x2803, GL_NEAREST=0x2600, GL_LINEAR=0x2601,
        GL_NEAREST_MIPMAP_NEAREST=0x2700, GL_LINEAR_MIPMAP_NEAREST=0x2701,
        GL_NEAREST_MIPMAP_LINEAR=0x2702, GL_LINEAR_MIPMAP_LINEAR=0x2703,
        GL_REPEAT=0x2901, GL_CLAMP_TO_EDGE=0x812f;
    int GL_TEXTURE_ENV=0x2300, GL_TEXTURE_ENV_MODE=0x2200, GL_TEXTURE_ENV_COLOR=0x2201,
        GL_MODULATE=0x2100, GL_DECAL=0x2101, GL_REPLACE=0x1e01, GL_ADD=0x0104;

    int glGetError();
    String glGetString(int name);
    void glGetIntegerv(int name, int[] values, int offset);
    void glGetIntegerv(int name, IntBuffer values);
    void glViewport(int x, int y, int width, int height);
    void glScissor(int x, int y, int width, int height);
    void glClearColor(float r, float g, float b, float a);
    void glClearColorx(int r, int g, int b, int a);
    void glClearDepthf(float depth);
    void glClearDepthx(int depth);
    void glClear(int mask);
    void glColor4f(float r, float g, float b, float a);
    void glColor4x(int r, int g, int b, int a);
    void glColorMask(boolean r, boolean g, boolean b, boolean a);
    void glDepthMask(boolean enabled);
    void glDepthRangef(float near, float far);
    void glDepthRangex(int near, int far);
    void glDepthFunc(int function);
    void glAlphaFunc(int function, float ref);
    void glAlphaFuncx(int function, int ref);
    void glFogf(int name, float param);
    void glFogfv(int name, float[] params, int offset);
    void glFogfv(int name, FloatBuffer params);
    void glFogx(int name, int param);
    void glFogxv(int name, int[] params, int offset);
    void glFogxv(int name, IntBuffer params);
    void glPolygonOffset(float factor, float units);
    void glPolygonOffsetx(int factor, int units);
    void glCullFace(int mode);
    void glFrontFace(int winding);
    void glShadeModel(int mode);
    void glBlendFunc(int source, int destination);
    void glEnable(int capability);
    void glDisable(int capability);
    void glHint(int target, int mode);
    void glMatrixMode(int mode);
    void glLoadIdentity();
    void glLoadMatrixf(float[] matrix, int offset);
    void glLoadMatrixf(FloatBuffer matrix);
    void glLoadMatrixx(int[] matrix, int offset);
    void glLoadMatrixx(IntBuffer matrix);
    void glMultMatrixf(float[] matrix, int offset);
    void glMultMatrixf(FloatBuffer matrix);
    void glMultMatrixx(int[] matrix, int offset);
    void glMultMatrixx(IntBuffer matrix);
    void glPushMatrix();
    void glPopMatrix();
    void glTranslatef(float x, float y, float z);
    void glTranslatex(int x, int y, int z);
    void glScalef(float x, float y, float z);
    void glScalex(int x, int y, int z);
    void glRotatef(float angle, float x, float y, float z);
    void glRotatex(int angle, int x, int y, int z);
    void glFrustumf(float l, float r, float b, float t, float n, float f);
    void glFrustumx(int l, int r, int b, int t, int n, int f);
    void glOrthof(float l, float r, float b, float t, float n, float f);
    void glOrthox(int l, int r, int b, int t, int n, int f);
    void glVertexPointer(int size, int type, int stride, Buffer pointer);
    void glColorPointer(int size, int type, int stride, Buffer pointer);
    void glNormalPointer(int type, int stride, Buffer pointer);
    void glEnableClientState(int array);
    void glDisableClientState(int array);
    void glDrawArrays(int mode, int first, int count);
    void glDrawElements(int mode, int count, int type, Buffer indices);
    void glReadPixels(int x, int y, int width, int height, int format, int type, Buffer pixels);
    void glPixelStorei(int name, int alignment);
    void glActiveTexture(int unit);
    void glClientActiveTexture(int unit);
    void glBindTexture(int target, int name);
    void glGenTextures(int count, int[] names, int offset);
    void glGenTextures(int count, IntBuffer names);
    void glDeleteTextures(int count, int[] names, int offset);
    void glDeleteTextures(int count, IntBuffer names);
    void glTexCoordPointer(int size, int type, int stride, Buffer pointer);
    void glMultiTexCoord4f(int unit, float s, float t, float r, float q);
    void glMultiTexCoord4x(int unit, int s, int t, int r, int q);
    void glTexImage2D(int target, int level, int internalFormat, int width, int height, int border,
            int format, int type, Buffer pixels);
    void glTexSubImage2D(int target, int level, int x, int y, int width, int height,
            int format, int type, Buffer pixels);
    void glTexParameterf(int target, int name, float value);
    void glTexParameterx(int target, int name, int value);
    void glTexEnvf(int target, int name, float value);
    void glTexEnvx(int target, int name, int value);
    void glTexEnvfv(int target, int name, float[] values, int offset);
    void glTexEnvfv(int target, int name, FloatBuffer values);
    void glTexEnvxv(int target, int name, int[] values, int offset);
    void glTexEnvxv(int target, int name, IntBuffer values);
    void glLightfv(int light, int name, float[] values, int offset);
    void glLightfv(int light, int name, FloatBuffer values);
    void glMaterialfv(int face, int name, float[] values, int offset);
    void glMaterialfv(int face, int name, FloatBuffer values);
    void glMaterialf(int face, int name, float value);
    void glNormal3f(float x, float y, float z);
    void glNormal3x(int x, int y, int z);
    void glFlush();
    void glFinish();
}
