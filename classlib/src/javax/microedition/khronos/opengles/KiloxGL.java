// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.nio.ShortBuffer;
import java.util.Hashtable;

/** Per-context GLES state. Native methods operate on ordinary guest objects. */
public final class KiloxGL extends GlesTextures {
    private Thread owner;
    private Object drawable;
    private Object readable;
    private float[] depth;
    private int readWidth, readHeight;
    private boolean firstBind = true;
    private final GlesArray vertices = new GlesArray();
    private final GlesArray colors = new GlesArray();
    private final GlesArray normals = new GlesArray();
    private final Hashtable buffers = new Hashtable();
    private int nextBuffer = 1;
    private int arrayName, elementName;
    private GlesBuffer arrayBuffer, elementBuffer;
    private float[] positions = new float[0];
    private float[] normalValues = new float[0];
    private byte[] colorValues = new byte[0];
    private short[] indexValues = new short[0];
    private int[] readPixels = new int[0];

    public void bind(Thread thread, Object draw, float[] depths, int width, int height,
            Object read, int readWidth, int readHeight) {
        owner = thread;
        drawable = draw;
        readable = read;
        depth = depths;
        this.readWidth = readWidth;
        this.readHeight = readHeight;
        if (firstBind) {
            initialViewport(width, height);
            firstBind = false;
        }
    }

    public void unbind() {
        owner = null;
        drawable = null;
        readable = null;
        depth = null;
    }

    private boolean current() {
        if (owner == null || owner != Thread.currentThread()) {
            fail(GL_INVALID_OPERATION);
            return false;
        }
        return true;
    }

    public void glClear(int mask) {
        if ((mask & ~(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT)) != 0) {
            fail(GL_INVALID_VALUE);
            return;
        }
        if (current() && !nativeClear(drawable, depth, raster, mask, clearColor, transforms[35])) {
            fail(GL_INVALID_OPERATION);
        }
    }

    private GlesArray array(int code) {
        switch (code) {
            case GL_VERTEX_ARRAY: return vertices;
            case GL_COLOR_ARRAY: return colors;
            case GL_NORMAL_ARRAY: return normals;
            case GL_TEXTURE_COORD_ARRAY: return textureCoordinates();
            default: fail(GL_INVALID_ENUM); return null;
        }
    }

    public void glEnableClientState(int code) {
        GlesArray array = array(code);
        if (array != null) array.enabled = true;
    }

    public void glDisableClientState(int code) {
        GlesArray array = array(code);
        if (array != null) array.enabled = false;
    }

    private boolean pointer(GlesArray array, int size, int type, int stride) {
        boolean scalar = type == GL_FLOAT || type == GL_FIXED;
        if (array == colors ? !scalar && type != GL_UNSIGNED_BYTE
                : !scalar && type != GL_BYTE && type != GL_SHORT) {
            fail(GL_INVALID_ENUM);
            return false;
        }
        if (stride < 0 || (array == colors ? size != 4 : size < 2 || size > 4)) {
            fail(GL_INVALID_VALUE);
            return false;
        }
        return true;
    }

    private static boolean directType(Buffer data, int type, int stride) {
        if (data instanceof ByteBuffer) return ((ByteBuffer) data).isDirect();
        if (data instanceof ShortBuffer) {
            return ((ShortBuffer) data).isDirect() && type == GL_SHORT && stride % 2 == 0;
        }
        if (data instanceof IntBuffer) {
            return ((IntBuffer) data).isDirect() && type == GL_FIXED && stride % 4 == 0;
        }
        return data instanceof FloatBuffer && ((FloatBuffer) data).isDirect() && type == GL_FLOAT && stride % 4 == 0;
    }

    private void clientPointer(GlesArray array, int size, int type, int stride, Buffer data) {
        if (arrayBuffer != null) throw new IllegalStateException();
        if (!pointer(array, size, type, stride)) return;
        if (!directType(data, type, stride)) throw new IllegalArgumentException();
        array.set(size, type, stride, GlesBuffer.view(data), null, 0);
    }

    private void bufferPointer(GlesArray array, int size, int type, int stride, int offset) {
        if (arrayBuffer == null) throw new IllegalStateException();
        if (!pointer(array, size, type, stride)) return;
        if (offset < 0) { fail(GL_INVALID_VALUE); return; }
        array.set(size, type, stride, null, arrayBuffer, offset);
    }

    public void glVertexPointer(int size, int type, int stride, Buffer data) {
        clientPointer(vertices, size, type, stride, data);
    }
    public void glNormalPointer(int type, int stride, Buffer data) { clientPointer(normals, 3, type, stride, data); }
    public void glColorPointer(int size, int type, int stride, Buffer data) {
        clientPointer(colors, size, type, stride, data);
    }
    public void glVertexPointer(int size, int type, int stride, int offset) {
        bufferPointer(vertices, size, type, stride, offset);
    }
    public void glNormalPointer(int type, int stride, int offset) { bufferPointer(normals, 3, type, stride, offset); }
    public void glColorPointer(int size, int type, int stride, int offset) {
        bufferPointer(colors, size, type, stride, offset);
    }
    public void glTexCoordPointer(int size, int type, int stride, Buffer data) {
        clientPointer(textureCoordinates(), size, type, stride, data);
    }
    public void glTexCoordPointer(int size, int type, int stride, int offset) {
        bufferPointer(textureCoordinates(), size, type, stride, offset);
    }

    private boolean mode(int mode, int count) {
        if (mode < GL_POINTS || mode > GL_TRIANGLE_FAN) { fail(GL_INVALID_ENUM); return false; }
        if (count < 0) { fail(GL_INVALID_VALUE); return false; }
        return current() && count > 0 && vertices.enabled;
    }

    public void glDrawArrays(int mode, int first, int count) {
        if (first < 0 || count > Integer.MAX_VALUE - first) { fail(GL_INVALID_VALUE); return; }
        if (mode(mode, count)) draw(mode, first, count, null, 0);
    }

    private int indexWidth(int type) {
        if (type == GL_UNSIGNED_BYTE) return 1;
        if (type == GL_UNSIGNED_SHORT) return 2;
        fail(GL_INVALID_ENUM);
        return 0;
    }

    public void glDrawElements(int mode, int count, int type, Buffer indices) {
        if (elementBuffer != null) throw new IllegalStateException();
        int width = indexWidth(type);
        if (width == 0 || !mode(mode, count)) return;
        if (!(indices instanceof ByteBuffer) && !(width == 2 && indices instanceof ShortBuffer)) {
            throw new IllegalArgumentException();
        }
        if ((long) count * width > GlesBuffer.available(indices)) throw new IllegalArgumentException();
        indexed(mode, count, width, indices, indices.position());
    }

    public void glDrawElements(int mode, int count, int type, int offset) {
        if (elementBuffer == null) throw new IllegalStateException();
        int width = indexWidth(type);
        if (width == 0 || !mode(mode, count)) return;
        if (offset < 0 || elementBuffer.data == null || offset + (long) count * width > elementBuffer.data.limit()) {
            fail(GL_INVALID_OPERATION); return;
        }
        indexed(mode, count, width, elementBuffer.data, offset);
    }

    private void indexed(int mode, int count, int width, Buffer indices, int offset) {
        if (indexValues.length < count) indexValues = new short[count];
        int largest = 0;
        for (int i = 0; i < count; i++) {
            int index;
            if (indices instanceof ShortBuffer) index = ((ShortBuffer) indices).get(offset + i) & 65535;
            else if (width == 1) index = ((ByteBuffer) indices).get(offset + i) & 255;
            else index = ((ByteBuffer) indices).getShort(offset + 2 * i) & 65535;
            indexValues[i] = (short) index;
            if (index > largest) largest = index;
        }
        draw(mode, 0, largest + 1, indexValues, count);
    }

    private void draw(int mode, int first, int count, short[] indices, int length) {
        int last = first + count - 1;
        if (!vertices.contains(last) || colors.enabled && !colors.contains(last)
                || normals.enabled && !normals.contains(last) || !textureArraysContain(last)) {
            fail(GL_INVALID_OPERATION);
            return;
        }
        if (count > Integer.MAX_VALUE / 4) { fail(GL_OUT_OF_MEMORY); return; }
        if (positions.length < count * 4) positions = new float[count * 4];
        if (colors.enabled && colorValues.length < count * 4) colorValues = new byte[count * 4];
        if (normalValues.length < count * 3) normalValues = new float[count * 3];
        for (int i = 0; i < count; i++) {
            int v = first + i, out = i * 4;
            positions[out] = vertices.component(v, 0, false);
            positions[out + 1] = vertices.component(v, 1, false);
            positions[out + 2] = vertices.size >= 3 ? vertices.component(v, 2, false) : 0;
            positions[out + 3] = vertices.size == 4 ? vertices.component(v, 3, false) : 1;
            if (colors.enabled) {
                for (int c = 0; c < 4; c++) colorValues[out + c] = (byte) colorByte(colors.component(v, c, true));
            }
            for (int c = 0; c < 3; c++) {
                normalValues[i * 3 + c] = normals.enabled ? normals.component(v, c, true) : normal[c];
            }
        }
        prepareMatrices();
        if (!nativeDraw(drawable, depth, raster, transforms, lighting, mode, count, positions,
                normalValues, colors.enabled ? colorValues : null, indices, length,
                prepareTextures(first, count))) fail(GL_INVALID_OPERATION);
    }

    public void glReadPixels(int x, int y, int width, int height, int format, int type, Buffer pixels) {
        if ((format != GL_RGBA && format != GL_RGB) || type != GL_UNSIGNED_BYTE) { fail(GL_INVALID_ENUM); return; }
        if (x < 0 || y < 0 || width < 0 || height < 0 || x > readWidth || y > readHeight
                || width > readWidth - x || height > readHeight - y) { fail(GL_INVALID_VALUE); return; }
        if (!(pixels instanceof ByteBuffer)) throw new IllegalArgumentException();
        if (width == 0 || height == 0 || !current()) return;
        int bpp = format == GL_RGBA ? 4 : 3;
        int row = width * bpp;
        int stride = (row + packAlignment - 1) & -packAlignment;
        require(pixels.remaining(), (height - 1) * stride + row);
        if (readPixels.length < width * height) readPixels = new int[width * height];
        if (!nativeRead(readable, x, y, width, height, readPixels)) { fail(GL_INVALID_OPERATION); return; }
        ByteBuffer dest = (ByteBuffer) pixels;
        for (int rowIndex = 0; rowIndex < height; rowIndex++) {
            int at = dest.position() + rowIndex * stride;
            for (int col = 0; col < width; col++) {
                int pixel = readPixels[rowIndex * width + col];
                dest.put(at++, (byte) (pixel >>> 16));
                dest.put(at++, (byte) (pixel >>> 8));
                dest.put(at++, (byte) pixel);
                if (bpp == 4) dest.put(at++, (byte) (pixel >>> 24));
            }
        }
    }

    private GlesBuffer bound(int target) {
        GlesBuffer buffer;
        if (target == GL_ARRAY_BUFFER) buffer = arrayBuffer;
        else if (target == GL_ELEMENT_ARRAY_BUFFER) buffer = elementBuffer;
        else { fail(GL_INVALID_ENUM); return null; }
        if (buffer == null) fail(GL_INVALID_OPERATION);
        return buffer;
    }
    int bufferBinding(int target) { return target == GL_ARRAY_BUFFER ? arrayName : elementName; }
    public boolean glIsBuffer(int name) {
        if (name == 0) return false;
        GlesBuffer found = (GlesBuffer) buffers.get(new Integer(name));
        return found != null && found.bound;
    }
    public void glBindBuffer(int target, int name) {
        if (target != GL_ARRAY_BUFFER && target != GL_ELEMENT_ARRAY_BUFFER) { fail(GL_INVALID_ENUM); return; }
        GlesBuffer buffer = null;
        if (name != 0) {
            Integer key = new Integer(name);
            buffer = (GlesBuffer) buffers.get(key);
            if (buffer == null) { buffer = new GlesBuffer(); buffers.put(key, buffer); }
            buffer.bound = true;
        }
        if (target == GL_ARRAY_BUFFER) { arrayName = name; arrayBuffer = buffer; }
        else { elementName = name; elementBuffer = buffer; }
    }
    public void glBufferData(int target, int size, Buffer data, int usage) {
        GlesBuffer buffer = bound(target);
        if (buffer == null) return;
        if (usage != GL_STATIC_DRAW && usage != GL_DYNAMIC_DRAW) { fail(GL_INVALID_ENUM); return; }
        if (size < 0) { fail(GL_INVALID_VALUE); return; }
        if (data != null && GlesBuffer.available(data) < size) throw new IllegalArgumentException();
        ByteBuffer replacement = ByteBuffer.allocateDirect(size);
        if (data != null) GlesBuffer.upload(replacement, 0, size, data);
        buffer.data = replacement;
        buffer.usage = usage;
    }
    public void glBufferSubData(int target, int offset, int size, Buffer data) {
        GlesBuffer buffer = bound(target);
        if (buffer == null) return;
        int capacity = buffer.data == null ? 0 : buffer.data.capacity();
        if (offset < 0 || size < 0 || offset + (long) size > capacity) { fail(GL_INVALID_VALUE); return; }
        if (data == null || GlesBuffer.available(data) < size) throw new IllegalArgumentException();
        if (size != 0) GlesBuffer.upload(buffer.data, offset, size, data);
    }
    private int generate() {
        Integer id;
        do { id = new Integer(nextBuffer++); } while (id.intValue() == 0 || buffers.get(id) != null);
        buffers.put(id, new GlesBuffer());
        return id.intValue();
    }
    private void delete(int name) {
        if (name == 0) return;
        buffers.remove(new Integer(name));
        if (name == arrayName) { arrayName = 0; arrayBuffer = null; }
        if (name == elementName) { elementName = 0; elementBuffer = null; }
    }
    public void glGenBuffers(int count,int[] out,int offset) {
        if (count < 0) { fail(GL_INVALID_VALUE); return; }
        if (out == null || offset < 0 || offset > out.length) throw new IllegalArgumentException();
        require(out.length - offset, count);
        for (int i = 0; i < count; i++) out[offset + i] = generate();
    }
    public void glGenBuffers(int count,IntBuffer out) {
        if (count < 0) { fail(GL_INVALID_VALUE); return; }
        if (out == null) throw new IllegalArgumentException();
        require(out.remaining(), count);
        for (int i = 0; i < count; i++) out.put(out.position() + i, generate());
    }
    public void glDeleteBuffers(int count,int[] values,int offset) {
        if (count < 0) { fail(GL_INVALID_VALUE); return; }
        if (values == null || offset < 0 || offset > values.length) throw new IllegalArgumentException();
        require(values.length - offset, count);
        for (int i = 0; i < count; i++) delete(values[offset + i]);
    }
    public void glDeleteBuffers(int count,IntBuffer values) {
        if (count < 0) { fail(GL_INVALID_VALUE); return; }
        if (values == null) throw new IllegalArgumentException();
        require(values.remaining(), count);
        for (int i = 0; i < count; i++) delete(values.get(values.position() + i));
    }
    private int bufferParameter(int target,int name) {
        GlesBuffer buffer = bound(target);
        if (buffer == null) return -1;
        if (name == GL_BUFFER_SIZE) return buffer.data == null ? 0 : buffer.data.capacity();
        if (name == GL_BUFFER_USAGE) return buffer.usage;
        fail(GL_INVALID_ENUM);
        return -1;
    }
    public void glGetBufferParameteriv(int target,int name,int[] out,int offset) {
        if (out == null || offset < 0 || offset >= out.length) throw new IllegalArgumentException();
        int result = bufferParameter(target,name);
        if (result >= 0) out[offset] = result;
    }
    public void glGetBufferParameteriv(int target,int name,IntBuffer out) {
        if (out == null || !out.hasRemaining()) throw new IllegalArgumentException();
        int result = bufferParameter(target,name);
        if (result >= 0) out.put(out.position(), result);
    }

    private static native boolean nativeClear(Object target, float[] depth, int[] state, int mask, int argb, float z);
    private static native boolean nativeDraw(Object target, float[] depth, int[] state, float[] matrices,
            float[] lighting, int mode, int count, float[] positions, float[] normals,
            byte[] colors, short[] indices, int indexCount, Object[][] textures);
    static native void downsample(byte[] source, byte[] dest, int width, int height, int components);
    private static native boolean nativeRead(Object target, int x, int y, int width, int height, int[] output);
}
