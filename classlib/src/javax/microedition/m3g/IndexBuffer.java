// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 IndexBuffer base class. */
public abstract class IndexBuffer extends Object3D {
    IndexBuffer() {}

    public abstract int getIndexCount();

    public abstract void getIndices(int[] indices);
}
