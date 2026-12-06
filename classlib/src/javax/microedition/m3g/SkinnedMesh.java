// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 SkinnedMesh with skeletal bone-weight blending. */
public class SkinnedMesh extends Mesh {
    private final Group skeleton;
    private Node[] bones = new Node[8];
    private int[] boneWeights = new int[8];
    private int[] boneFirstVertex = new int[8];
    private int[] boneVertexCount = new int[8];
    private Transform[] invBindPoses = new Transform[8];
    private int boneEntryCount;

    public SkinnedMesh(VertexBuffer vertices, IndexBuffer[] submeshes, Appearance[] appearances, Group skeleton) {
        super(vertices, submeshes, appearances);
        if (skeleton == null) {
            throw new NullPointerException();
        }
        if (skeleton.parent != null || skeleton instanceof World) {
            throw new IllegalArgumentException();
        }
        this.skeleton = skeleton;
        this.skeleton.parent = this;
    }

    public SkinnedMesh(VertexBuffer vertices, IndexBuffer submesh, Appearance appearance, Group skeleton) {
        super(vertices, submesh, appearance);
        if (skeleton == null) {
            throw new NullPointerException();
        }
        if (skeleton.parent != null || skeleton instanceof World) {
            throw new IllegalArgumentException();
        }
        this.skeleton = skeleton;
        this.skeleton.parent = this;
    }

    Object3D duplicateImpl() {
        Group skelCopy = (Group) skeleton.duplicate();
        SkinnedMesh copy = new SkinnedMesh(vertices, submeshes, appearances, skelCopy);
        copyNodeTo(copy);
        for (int i = 0; i < boneEntryCount; i++) {
            Node mappedBone = findMappedNode(skeleton, skelCopy, bones[i]);
            if (mappedBone != null) {
                copy.addTransformRaw(mappedBone, boneWeights[i], boneFirstVertex[i], boneVertexCount[i], invBindPoses[i]);
            }
        }
        return copy;
    }

    private static Node findMappedNode(Node orig, Node copy, Node target) {
        if (orig == target) {
            return copy;
        }
        if (orig instanceof Group && copy instanceof Group) {
            Group og = (Group) orig;
            Group cg = (Group) copy;
            int n = og.getChildCount();
            for (int i = 0; i < n; i++) {
                Node found = findMappedNode(og.getChild(i), cg.getChild(i), target);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    public int getReferences(Object3D[] references) {
        int count = super.getReferences(references);
        if (references != null) references[count] = skeleton;
        return count + 1;
    }

    public Group getSkeleton() {
        return skeleton;
    }

    public void addTransform(Node bone, int weight, int firstVertex, int numVertices) {
        if (bone == null) {
            throw new NullPointerException();
        }
        if (weight <= 0 || numVertices <= 0 || firstVertex < 0) {
            throw new IllegalArgumentException();
        }
        if (firstVertex + numVertices > 65535) {
            throw new IndexOutOfBoundsException();
        }
        Transform bind = new Transform();
        if (!bone.getTransformTo(this, bind)) {
            throw new IllegalArgumentException();
        }
        bind.invert();
        addTransformRaw(bone, weight, firstVertex, numVertices, bind);
    }

    private void addTransformRaw(Node bone, int weight, int first, int count, Transform invBind) {
        if (boneEntryCount == bones.length) {
            int next = bones.length * 2;
            Node[] nb = new Node[next];
            int[] nw = new int[next];
            int[] nf = new int[next];
            int[] nc = new int[next];
            Transform[] ni = new Transform[next];
            System.arraycopy(bones, 0, nb, 0, boneEntryCount);
            System.arraycopy(boneWeights, 0, nw, 0, boneEntryCount);
            System.arraycopy(boneFirstVertex, 0, nf, 0, boneEntryCount);
            System.arraycopy(boneVertexCount, 0, nc, 0, boneEntryCount);
            System.arraycopy(invBindPoses, 0, ni, 0, boneEntryCount);
            bones = nb;
            boneWeights = nw;
            boneFirstVertex = nf;
            boneVertexCount = nc;
            invBindPoses = ni;
        }
        bones[boneEntryCount] = bone;
        boneWeights[boneEntryCount] = weight;
        boneFirstVertex[boneEntryCount] = first;
        boneVertexCount[boneEntryCount] = count;
        invBindPoses[boneEntryCount] = new Transform(invBind);
        boneEntryCount++;
    }

    public void getBoneTransform(Node bone, Transform transform) {
        if (bone == null || transform == null) {
            throw new NullPointerException();
        }
        for (int i = 0; i < boneEntryCount; i++) {
            if (bones[i] == bone) {
                transform.set(invBindPoses[i]);
                return;
            }
        }
        throw new IllegalArgumentException();
    }

    private boolean isDescendantOfSkeleton(Node bone) {
        Node cur = bone;
        while (cur != null) {
            if (cur == skeleton) {
                return true;
            }
            cur = cur.parent;
        }
        return false;
    }

    public int getBoneVertices(Node bone, int[] indices, float[] weights) {
        if (bone == null) {
            throw new NullPointerException();
        }
        if (!isDescendantOfSkeleton(bone)) {
            throw new IllegalArgumentException();
        }
        int vCount = vertices != null && vertices.positions != null ? vertices.positions.vertexCount : 0;
        for (int i = 0; i < boneEntryCount; i++) {
            int end = boneFirstVertex[i] + boneVertexCount[i];
            if (end > vCount) {
                vCount = end;
            }
        }
        if (vCount == 0) {
            return 0;
        }
        int[] totalWeights = new int[vCount];
        int[] boneVertWeights = new int[vCount];
        for (int i = 0; i < boneEntryCount; i++) {
            int w = boneWeights[i];
            int first = boneFirstVertex[i];
            int end = first + boneVertexCount[i];
            boolean match = bones[i] == bone;
            for (int v = first; v < end; v++) {
                totalWeights[v] += w;
                if (match) {
                    boneVertWeights[v] += w;
                }
            }
        }
        int total = 0;
        for (int v = 0; v < vCount; v++) {
            if (boneVertWeights[v] > 0) {
                total++;
            }
        }
        if (indices != null || weights != null) {
            if ((indices != null && indices.length < total) || (weights != null && weights.length < total)) {
                throw new IllegalArgumentException();
            }
            int pos = 0;
            for (int v = 0; v < vCount; v++) {
                int bw = boneVertWeights[v];
                if (bw > 0) {
                    if (indices != null) indices[pos] = v;
                    if (weights != null) weights[pos] = (float) bw / (float) totalWeights[v];
                    pos++;
                }
            }
        }
        return total;
    }

    /** Computes inverse-transpose of the upper-left 3x3 block of row-major 4x4 matrix m. */
    private static void computeNormalMatrix3x3(float[] m, float[] nm) {
        float m00 = m[0], m01 = m[1], m02 = m[2];
        float m10 = m[4], m11 = m[5], m12 = m[6];
        float m20 = m[8], m21 = m[9], m22 = m[10];
        float c00 = m11 * m22 - m12 * m21;
        float c01 = -(m10 * m22 - m12 * m20);
        float c02 = m10 * m21 - m11 * m20;
        float det = m00 * c00 + m01 * c01 + m02 * c02;
        if (det > -1e-12f && det < 1e-12f) {
            nm[0] = m00; nm[1] = m01; nm[2] = m02;
            nm[3] = m10; nm[4] = m11; nm[5] = m12;
            nm[6] = m20; nm[7] = m21; nm[8] = m22;
            return;
        }
        float invDet = 1.0f / det;
        nm[0] = c00 * invDet;
        nm[1] = c01 * invDet;
        nm[2] = c02 * invDet;
        nm[3] = -(m01 * m22 - m02 * m21) * invDet;
        nm[4] = (m00 * m22 - m02 * m20) * invDet;
        nm[5] = -(m00 * m21 - m01 * m20) * invDet;
        nm[6] = (m01 * m12 - m02 * m11) * invDet;
        nm[7] = -(m00 * m12 - m02 * m10) * invDet;
        nm[8] = (m00 * m11 - m01 * m10) * invDet;
    }

    /** Evaluates current skeletal pose into a renderable VertexBuffer. */
    VertexBuffer evaluateSkinnedBuffer() {
        if (boneEntryCount == 0 || vertices.positions == null) {
            return vertices;
        }
        int vCount = vertices.positions.vertexCount;
        boolean hasNormals = vertices.normals != null && vertices.normals.vertexCount >= vCount;
        float[] accPos = new float[vCount * 3];
        float[] accNorm = hasNormals ? new float[vCount * 3] : null;
        float[] accWeight = new float[vCount];

        Transform boneToMesh = new Transform();
        Transform skinMat = new Transform();
        float[] pt = new float[4];
        float[] nm = hasNormals ? new float[9] : null;

        for (int i = 0; i < boneEntryCount; i++) {
            if (!bones[i].getTransformTo(this, boneToMesh)) {
                continue;
            }
            skinMat.set(boneToMesh);
            skinMat.postMultiply(invBindPoses[i]);
            if (hasNormals) {
                computeNormalMatrix3x3(skinMat.m, nm);
            }
            float w = (float) boneWeights[i];
            int first = boneFirstVertex[i];
            int end = Math.min(vCount, first + boneVertexCount[i]);
            for (int v = first; v < end; v++) {
                pt[0] = vertices.positions.getComponentAsFloat(v, 0) * vertices.posScale + vertices.posBias[0];
                pt[1] = vertices.positions.getComponentAsFloat(v, 1) * vertices.posScale + vertices.posBias[1];
                pt[2] = vertices.positions.getComponentAsFloat(v, 2) * vertices.posScale + vertices.posBias[2];
                pt[3] = 1.0f;
                skinMat.transform(pt);
                int o = v * 3;
                accPos[o] += pt[0] * w;
                accPos[o + 1] += pt[1] * w;
                accPos[o + 2] += pt[2] * w;
                if (hasNormals) {
                    float nx = vertices.normals.getComponentAsFloat(v, 0);
                    float ny = vertices.normals.getComponentAsFloat(v, 1);
                    float nz = vertices.normals.getComponentAsFloat(v, 2);
                    accNorm[o] += (nm[0] * nx + nm[1] * ny + nm[2] * nz) * w;
                    accNorm[o + 1] += (nm[3] * nx + nm[4] * ny + nm[5] * nz) * w;
                    accNorm[o + 2] += (nm[6] * nx + nm[7] * ny + nm[8] * nz) * w;
                }
                accWeight[v] += w;
            }
        }

        // Normalize weighted positions and quantize into short VertexArray with tight scale/bias.
        float maxAbs = 0.001f;
        for (int v = 0; v < vCount; v++) {
            int o = v * 3;
            if (accWeight[v] > 0.0f) {
                float inv = 1.0f / accWeight[v];
                accPos[o] *= inv;
                accPos[o + 1] *= inv;
                accPos[o + 2] *= inv;
            } else {
                accPos[o] = vertices.positions.getComponentAsFloat(v, 0) * vertices.posScale + vertices.posBias[0];
                accPos[o + 1] = vertices.positions.getComponentAsFloat(v, 1) * vertices.posScale + vertices.posBias[1];
                accPos[o + 2] = vertices.positions.getComponentAsFloat(v, 2) * vertices.posScale + vertices.posBias[2];
            }
            maxAbs = Math.max(maxAbs, Math.abs(accPos[o]));
            maxAbs = Math.max(maxAbs, Math.abs(accPos[o + 1]));
            maxAbs = Math.max(maxAbs, Math.abs(accPos[o + 2]));
        }

        float scale = maxAbs / 32767.0f;
        float invScale = 1.0f / scale;
        short[] packed = new short[vCount * 3];
        for (int i = 0; i < packed.length; i++) {
            int q = (int) Math.floor(accPos[i] * invScale + 0.5f);
            if (q < -32767) q = -32767;
            if (q > 32767) q = 32767;
            packed[i] = (short) q;
        }

        VertexArray skinnedPos = new VertexArray(vCount, 3, 2);
        skinnedPos.set(0, vCount, packed);

        VertexBuffer out = (VertexBuffer) vertices.duplicate();
        out.setPositions(skinnedPos, scale, null);
        if (hasNormals) {
            byte[] packedNorm = new byte[vCount * 3];
            for (int v = 0; v < vCount; v++) {
                int o = v * 3;
                float nx, ny, nz;
                if (accWeight[v] > 0.0f) {
                    nx = accNorm[o];
                    ny = accNorm[o + 1];
                    nz = accNorm[o + 2];
                } else {
                    nx = vertices.normals.getComponentAsFloat(v, 0);
                    ny = vertices.normals.getComponentAsFloat(v, 1);
                    nz = vertices.normals.getComponentAsFloat(v, 2);
                }
                double len = Math.sqrt((double) nx * nx + (double) ny * ny + (double) nz * nz);
                if (len > 1e-12) {
                    float inv = (float) (127.0 / len);
                    int qx = (int) Math.floor(nx * inv + 0.5f);
                    int qy = (int) Math.floor(ny * inv + 0.5f);
                    int qz = (int) Math.floor(nz * inv + 0.5f);
                    if (qx < -127) qx = -127; else if (qx > 127) qx = 127;
                    if (qy < -127) qy = -127; else if (qy > 127) qy = 127;
                    if (qz < -127) qz = -127; else if (qz > 127) qz = 127;
                    packedNorm[o] = (byte) qx;
                    packedNorm[o + 1] = (byte) qy;
                    packedNorm[o + 2] = (byte) qz;
                }
            }
            VertexArray skinnedNorm = new VertexArray(vCount, 3, 1);
            skinnedNorm.set(0, vCount, packedNorm);
            out.setNormals(skinnedNorm);
        }
        return out;
    }
}
