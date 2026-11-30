// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Group scene-graph container node. */
public class Group extends Node {
    private Node[] children = new Node[4];
    private int childCount;

    public Group() {}

    void copyGroupTo(Group dst) {
        copyNodeTo(dst);
        for (int i = 0; i < childCount; i++) {
            Node childCopy = (Node) children[i].duplicate();
            dst.addChild(childCopy);
        }
    }

    Object3D duplicateImpl() {
        Group copy = new Group();
        copyGroupTo(copy);
        return copy;
    }

    public int getReferences(Object3D[] references) {
        if (references != null) {
            for (int i = 0; i < childCount; i++) {
                references[i] = children[i];
            }
        }
        return childCount;
    }

    public void addChild(Node child) {
        if (child == null) {
            throw new NullPointerException();
        }
        if (child == this || child instanceof World || child.parent != null) {
            throw new IllegalArgumentException();
        }
        // Prevent cycles: child must not be an ancestor of this group.
        Node ancestor = this.parent;
        while (ancestor != null) {
            if (ancestor == child) {
                throw new IllegalArgumentException();
            }
            ancestor = ancestor.parent;
        }
        if (childCount == children.length) {
            Node[] next = new Node[children.length * 2];
            System.arraycopy(children, 0, next, 0, childCount);
            children = next;
        }
        children[childCount++] = child;
        child.parent = this;
    }

    public void removeChild(Node child) {
        if (child == null || child.parent != this) {
            return;
        }
        for (int i = 0; i < childCount; i++) {
            if (children[i] == child) {
                int remaining = childCount - i - 1;
                if (remaining > 0) {
                    System.arraycopy(children, i + 1, children, i, remaining);
                }
                children[--childCount] = null;
                child.parent = null;
                return;
            }
        }
    }

    public int getChildCount() {
        return childCount;
    }

    public Node getChild(int index) {
        if (index < 0 || index >= childCount) {
            throw new IndexOutOfBoundsException();
        }
        return children[index];
    }

    public boolean pick(
        int scope,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        RayIntersection ri
    ) {
        if (dx == 0.0f && dy == 0.0f && dz == 0.0f) {
            throw new IllegalArgumentException();
        }
        RayIntersection best = new RayIntersection();
        best.distance = Float.POSITIVE_INFINITY;
        best.ray[0] = ox;
        best.ray[1] = oy;
        best.ray[2] = oz;
        best.ray[3] = dx;
        best.ray[4] = dy;
        best.ray[5] = dz;

        pickSubtree(this, new Transform(), scope, ox, oy, oz, dx, dy, dz, best);
        if (best.intersected == null) {
            return false;
        }
        if (ri != null) {
            ri.intersected = best.intersected;
            ri.distance = best.distance;
            ri.submeshIndex = best.submeshIndex;
            ri.texS[0] = best.texS[0];
            ri.texS[1] = best.texS[1];
            ri.texT[0] = best.texT[0];
            ri.texT[1] = best.texT[1];
            ri.normalX = best.normalX;
            ri.normalY = best.normalY;
            ri.normalZ = best.normalZ;
            System.arraycopy(best.ray, 0, ri.ray, 0, 6);
        }
        return true;
    }

    public boolean pick(int scope, float x, float y, Camera camera, RayIntersection ri) {
        if (camera == null) {
            throw new NullPointerException();
        }
        Transform camToGroup = new Transform();
        if (!camera.getTransformTo(this, camToGroup)) {
            throw new IllegalStateException();
        }
        Transform proj = new Transform();
        camera.getProjection(proj);
        proj.invert();

        float ndcX = x * 2.0f - 1.0f;
        float ndcY = 1.0f - y * 2.0f;
        float[] pNear = new float[] { ndcX, ndcY, -1.0f, 1.0f };
        float[] pFar = new float[] { ndcX, ndcY, 1.0f, 1.0f };
        proj.transform(pNear);
        proj.transform(pFar);
        if (pNear[3] != 0.0f) {
            pNear[0] /= pNear[3];
            pNear[1] /= pNear[3];
            pNear[2] /= pNear[3];
            pNear[3] = 1.0f;
        }
        if (pFar[3] != 0.0f) {
            pFar[0] /= pFar[3];
            pFar[1] /= pFar[3];
            pFar[2] /= pFar[3];
            pFar[3] = 1.0f;
        }
        camToGroup.transform(pNear);
        camToGroup.transform(pFar);
        float dx = pFar[0] - pNear[0];
        float dy = pFar[1] - pNear[1];
        float dz = pFar[2] - pNear[2];
        return pick(scope, pNear[0], pNear[1], pNear[2], dx, dy, dz, ri);
    }

    private static void pickSubtree(
        Group group,
        Transform groupToRoot,
        int scope,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        RayIntersection best
    ) {
        if (!group.isPickingEnabled()) {
            return;
        }
        Transform local = new Transform();
        for (int i = 0; i < group.childCount; i++) {
            Node child = group.children[i];
            if (!child.isPickingEnabled()) {
                continue;
            }
            child.getCompositeTransform(local);
            Transform childToRoot = new Transform(groupToRoot);
            childToRoot.postMultiply(local);
            if (child instanceof Mesh && (child.getScope() & scope) != 0) {
                pickMesh((Mesh) child, childToRoot, ox, oy, oz, dx, dy, dz, best);
            } else if (child instanceof Group) {
                pickSubtree((Group) child, childToRoot, scope, ox, oy, oz, dx, dy, dz, best);
            }
        }
    }

    private static void pickMesh(
        Mesh mesh,
        Transform meshToRoot,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        RayIntersection best
    ) {
        VertexBuffer vb = mesh instanceof SkinnedMesh
            ? ((SkinnedMesh) mesh).evaluateSkinnedBuffer()
            : (mesh instanceof MorphingMesh ? ((MorphingMesh) mesh).evaluateMorphedBuffer() : mesh.vertices);
        if (vb == null || vb.positions == null) {
            return;
        }
        int vCount = vb.positions.vertexCount;
        float[] pts = new float[vCount * 4];
        for (int v = 0; v < vCount; v++) {
            int o = v * 4;
            pts[o] = vb.positions.getComponentAsFloat(v, 0) * vb.posScale + vb.posBias[0];
            pts[o + 1] = vb.positions.getComponentAsFloat(v, 1) * vb.posScale + vb.posBias[1];
            pts[o + 2] = vb.positions.getComponentAsFloat(v, 2) * vb.posScale + vb.posBias[2];
            pts[o + 3] = 1.0f;
        }
        meshToRoot.transform(pts);

        int subCount = mesh.getSubmeshCount();
        for (int s = 0; s < subCount; s++) {
            IndexBuffer ib = mesh.getIndexBuffer(s);
            int idxCount = ib.getIndexCount();
            if (idxCount < 3) {
                continue;
            }
            int[] indices = new int[idxCount];
            ib.getIndices(indices);
            for (int t = 0; t + 2 < idxCount; t += 3) {
                int i0 = indices[t] * 4;
                int i1 = indices[t + 1] * 4;
                int i2 = indices[t + 2] * 4;
                if (i0 < 0 || i1 < 0 || i2 < 0 || i0 + 2 >= pts.length || i1 + 2 >= pts.length || i2 + 2 >= pts.length) {
                    continue;
                }
                float v0x = pts[i0], v0y = pts[i0 + 1], v0z = pts[i0 + 2];
                float e1x = pts[i1] - v0x, e1y = pts[i1 + 1] - v0y, e1z = pts[i1 + 2] - v0z;
                float e2x = pts[i2] - v0x, e2y = pts[i2 + 1] - v0y, e2z = pts[i2 + 2] - v0z;

                // Moller-Trumbore ray-triangle intersection.
                float px = dy * e2z - dz * e2y;
                float py = dz * e2x - dx * e2z;
                float pz = dx * e2y - dy * e2x;
                float det = e1x * px + e1y * py + e1z * pz;
                if (det > -1e-7f && det < 1e-7f) {
                    continue;
                }
                float invDet = 1.0f / det;
                float tx = ox - v0x, ty = oy - v0y, tz = oz - v0z;
                float u = (tx * px + ty * py + tz * pz) * invDet;
                if (u < 0.0f || u > 1.0f) {
                    continue;
                }
                float qx = ty * e1z - tz * e1y;
                float qy = tz * e1x - tx * e1z;
                float qz = tx * e1y - ty * e1x;
                float v = (dx * qx + dy * qy + dz * qz) * invDet;
                if (v < 0.0f || u + v > 1.0f) {
                    continue;
                }
                float dist = (e2x * qx + e2y * qy + e2z * qz) * invDet;
                if (dist >= 0.0f && dist < best.distance) {
                    best.intersected = mesh;
                    best.distance = dist;
                    best.submeshIndex = s;
                    float nx = e1y * e2z - e1z * e2y;
                    float ny = e1z * e2x - e1x * e2z;
                    float nz = e1x * e2y - e1y * e2x;
                    double nLen = Math.sqrt((double) nx * nx + (double) ny * ny + (double) nz * nz);
                    if (nLen > 1e-12) {
                        best.normalX = (float) (nx / nLen);
                        best.normalY = (float) (ny / nLen);
                        best.normalZ = (float) (nz / nLen);
                    }
                }
            }
        }
    }
}
