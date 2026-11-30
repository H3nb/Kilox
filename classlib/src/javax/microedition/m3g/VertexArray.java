// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 VertexArray (signed byte or short components). */
public class VertexArray extends Object3D {
    final int vertexCount;
    final int componentCount;
    final int componentSize;
    final byte[] byteValues;
    final short[] shortValues;

    public VertexArray(int numVertices, int numComponents, int componentSize) {
        if (numVertices < 1 || numVertices > 65535
            || numComponents < 2 || numComponents > 4
            || (componentSize != 1 && componentSize != 2)) {
            throw new IllegalArgumentException();
        }
        this.vertexCount = numVertices;
        this.componentCount = numComponents;
        this.componentSize = componentSize;
        if (componentSize == 1) {
            this.byteValues = new byte[numVertices * numComponents];
            this.shortValues = null;
        } else {
            this.byteValues = null;
            this.shortValues = new short[numVertices * numComponents];
        }
    }

    Object3D duplicateImpl() {
        VertexArray copy = new VertexArray(vertexCount, componentCount, componentSize);
        if (byteValues != null) {
            System.arraycopy(byteValues, 0, copy.byteValues, 0, byteValues.length);
        } else {
            System.arraycopy(shortValues, 0, copy.shortValues, 0, shortValues.length);
        }
        return copy;
    }

    public void set(int firstVertex, int numVertices, byte[] values) {
        if (values == null) {
            throw new NullPointerException();
        }
        if (componentSize != 1) {
            throw new IllegalStateException();
        }
        if (numVertices < 0 || values.length < numVertices * componentCount) {
            throw new IllegalArgumentException();
        }
        if (firstVertex < 0 || firstVertex + numVertices > vertexCount) {
            throw new IndexOutOfBoundsException();
        }
        System.arraycopy(values, 0, byteValues, firstVertex * componentCount, numVertices * componentCount);
    }

    public void set(int firstVertex, int numVertices, short[] values) {
        if (values == null) {
            throw new NullPointerException();
        }
        if (componentSize != 2) {
            throw new IllegalStateException();
        }
        if (numVertices < 0 || values.length < numVertices * componentCount) {
            throw new IllegalArgumentException();
        }
        if (firstVertex < 0 || firstVertex + numVertices > vertexCount) {
            throw new IndexOutOfBoundsException();
        }
        System.arraycopy(values, 0, shortValues, firstVertex * componentCount, numVertices * componentCount);
    }

    public void get(int firstVertex, int numVertices, byte[] values) {
        if (values == null) {
            throw new NullPointerException();
        }
        if (componentSize != 1) {
            throw new IllegalStateException();
        }
        if (numVertices < 0 || values.length < numVertices * componentCount) {
            throw new IllegalArgumentException();
        }
        if (firstVertex < 0 || firstVertex + numVertices > vertexCount) {
            throw new IndexOutOfBoundsException();
        }
        System.arraycopy(byteValues, firstVertex * componentCount, values, 0, numVertices * componentCount);
    }

    public void get(int firstVertex, int numVertices, short[] values) {
        if (values == null) {
            throw new NullPointerException();
        }
        if (componentSize != 2) {
            throw new IllegalStateException();
        }
        if (numVertices < 0 || values.length < numVertices * componentCount) {
            throw new IllegalArgumentException();
        }
        if (firstVertex < 0 || firstVertex + numVertices > vertexCount) {
            throw new IndexOutOfBoundsException();
        }
        System.arraycopy(shortValues, firstVertex * componentCount, values, 0, numVertices * componentCount);
    }

    public int getComponentCount() {
        return componentCount;
    }

    public int getComponentType() {
        return componentSize;
    }

    public int getVertexCount() {
        return vertexCount;
    }

    float getComponentAsFloat(int vertex, int comp) {
        int idx = vertex * componentCount + comp;
        return byteValues != null ? (float) byteValues[idx] : (float) shortValues[idx];
    }
}
