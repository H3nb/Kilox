// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 TriangleStripArray index buffer. */
public class TriangleStripArray extends IndexBuffer {
    final int[] stripIndices;
    final int[] stripLengths;
    final int triangleIndexCount;

    public TriangleStripArray(int firstIndex, int[] stripLengths) {
        if (stripLengths == null) {
            throw new NullPointerException();
        }
        if (stripLengths.length == 0 || firstIndex < 0) {
            throw new IllegalArgumentException();
        }
        int totalStripVerts = 0;
        int triCount = 0;
        for (int i = 0; i < stripLengths.length; i++) {
            int len = stripLengths[i];
            if (len < 3) {
                throw new IllegalArgumentException();
            }
            totalStripVerts += len;
            triCount += (len - 2);
        }
        if (firstIndex + totalStripVerts > 65535) {
            throw new IllegalArgumentException();
        }
        this.stripLengths = new int[stripLengths.length];
        System.arraycopy(stripLengths, 0, this.stripLengths, 0, stripLengths.length);
        this.stripIndices = new int[totalStripVerts];
        for (int i = 0; i < totalStripVerts; i++) {
            this.stripIndices[i] = firstIndex + i;
        }
        this.triangleIndexCount = triCount * 3;
    }

    public TriangleStripArray(int[] indices, int[] stripLengths) {
        if (indices == null || stripLengths == null) {
            throw new NullPointerException();
        }
        if (stripLengths.length == 0) {
            throw new IllegalArgumentException();
        }
        int totalStripVerts = 0;
        int triCount = 0;
        for (int i = 0; i < stripLengths.length; i++) {
            int len = stripLengths[i];
            if (len < 3) {
                throw new IllegalArgumentException();
            }
            totalStripVerts += len;
            triCount += (len - 2);
        }
        if (indices.length < totalStripVerts) {
            throw new IllegalArgumentException();
        }
        for (int i = 0; i < totalStripVerts; i++) {
            if (indices[i] < 0 || indices[i] > 65535) {
                throw new IllegalArgumentException();
            }
        }
        this.stripLengths = new int[stripLengths.length];
        System.arraycopy(stripLengths, 0, this.stripLengths, 0, stripLengths.length);
        this.stripIndices = new int[totalStripVerts];
        System.arraycopy(indices, 0, this.stripIndices, 0, totalStripVerts);
        this.triangleIndexCount = triCount * 3;
    }

    Object3D duplicateImpl() {
        return new TriangleStripArray(stripIndices, stripLengths);
    }

    public int getIndexCount() {
        return triangleIndexCount;
    }

    public void getIndices(int[] indices) {
        if (indices == null) {
            throw new NullPointerException();
        }
        if (indices.length < triangleIndexCount) {
            throw new IllegalArgumentException();
        }
        int srcPos = 0;
        int dstPos = 0;
        for (int s = 0; s < stripLengths.length; s++) {
            int len = stripLengths[s];
            for (int i = 0; i < len - 2; i++) {
                int i0 = stripIndices[srcPos + i];
                int i1 = stripIndices[srcPos + i + 1];
                int i2 = stripIndices[srcPos + i + 2];
                if ((i & 1) == 0) {
                    indices[dstPos++] = i0;
                    indices[dstPos++] = i1;
                    indices[dstPos++] = i2;
                } else {
                    indices[dstPos++] = i1;
                    indices[dstPos++] = i0;
                    indices[dstPos++] = i2;
                }
            }
            srcPos += len;
        }
    }
}
