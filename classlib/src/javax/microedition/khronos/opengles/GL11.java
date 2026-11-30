// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.Buffer;
import java.nio.IntBuffer;

public interface GL11 extends GL10 {
    int GL_ARRAY_BUFFER=0x8892, GL_ELEMENT_ARRAY_BUFFER=0x8893, GL_ARRAY_BUFFER_BINDING=0x8894,
        GL_ELEMENT_ARRAY_BUFFER_BINDING=0x8895, GL_STATIC_DRAW=0x88e4, GL_DYNAMIC_DRAW=0x88e8,
        GL_BUFFER_SIZE=0x8764, GL_BUFFER_USAGE=0x8765;
    int GL_GENERATE_MIPMAP=0x8191;
    void glBindBuffer(int target, int buffer);
    void glGenBuffers(int count, int[] buffers, int offset);
    void glGenBuffers(int count, IntBuffer buffers);
    void glDeleteBuffers(int count, int[] buffers, int offset);
    void glDeleteBuffers(int count, IntBuffer buffers);
    boolean glIsBuffer(int buffer);
    void glBufferData(int target, int size, Buffer data, int usage);
    void glBufferSubData(int target, int offset, int size, Buffer data);
    void glGetBufferParameteriv(int target, int name, int[] values, int offset);
    void glGetBufferParameteriv(int target, int name, IntBuffer values);
    void glVertexPointer(int size, int type, int stride, int offset);
    void glColorPointer(int size, int type, int stride, int offset);
    void glNormalPointer(int type, int stride, int offset);
    void glDrawElements(int mode, int count, int type, int offset);
    void glTexCoordPointer(int size, int type, int stride, int offset);
    boolean glIsTexture(int name);
    void glTexParameteri(int target, int name, int value);
    void glTexEnvi(int target, int name, int value);
}
