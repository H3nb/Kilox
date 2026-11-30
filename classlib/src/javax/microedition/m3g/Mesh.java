// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Mesh scene-graph geometry node. */
public class Mesh extends Node {
    final VertexBuffer vertices;
    final IndexBuffer[] submeshes;
    final Appearance[] appearances;

    public Mesh(VertexBuffer vertices, IndexBuffer[] submeshes, Appearance[] appearances) {
        if (vertices == null || submeshes == null) {
            throw new NullPointerException();
        }
        if (submeshes.length == 0) {
            throw new IllegalArgumentException();
        }
        if (appearances != null && appearances.length < submeshes.length) {
            throw new IllegalArgumentException();
        }
        this.vertices = vertices;
        this.submeshes = new IndexBuffer[submeshes.length];
        this.appearances = new Appearance[submeshes.length];
        for (int i = 0; i < submeshes.length; i++) {
            if (submeshes[i] == null) {
                throw new NullPointerException();
            }
            this.submeshes[i] = submeshes[i];
            if (appearances != null) {
                this.appearances[i] = appearances[i];
            }
        }
    }

    public Mesh(VertexBuffer vertices, IndexBuffer submesh, Appearance appearance) {
        if (vertices == null || submesh == null) {
            throw new NullPointerException();
        }
        this.vertices = vertices;
        this.submeshes = new IndexBuffer[] { submesh };
        this.appearances = new Appearance[] { appearance };
    }

    Object3D duplicateImpl() {
        Mesh copy = new Mesh(vertices, submeshes, appearances);
        copyNodeTo(copy);
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = 0;
        if (references != null) references[count] = vertices;
        count++;
        for (int i = 0; i < submeshes.length; i++) {
            if (references != null) references[count] = submeshes[i];
            count++;
        }
        for (int i = 0; i < appearances.length; i++) {
            if (appearances[i] != null) {
                if (references != null) references[count] = appearances[i];
                count++;
            }
        }
        return count;
    }

    public void setAppearance(int index, Appearance appearance) {
        if (index < 0 || index >= appearances.length) {
            throw new IndexOutOfBoundsException();
        }
        appearances[index] = appearance;
    }

    public Appearance getAppearance(int index) {
        if (index < 0 || index >= appearances.length) {
            throw new IndexOutOfBoundsException();
        }
        return appearances[index];
    }

    public IndexBuffer getIndexBuffer(int index) {
        if (index < 0 || index >= submeshes.length) {
            throw new IndexOutOfBoundsException();
        }
        return submeshes[index];
    }

    public VertexBuffer getVertexBuffer() {
        return vertices;
    }

    public int getSubmeshCount() {
        return submeshes.length;
    }
}
