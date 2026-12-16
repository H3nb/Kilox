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
    private int[] entryBoneIdx = new int[8];
    private int boneEntryCount;

    private Node[] uniqueBones = new Node[8];
    private int uniqueBoneCount;

    // Reusable per-instance evaluation scratch & output cache (never aliased by duplicateImpl).
    private Transform[] uniqueBoneMats;
    private boolean[] uniqueBoneValid;
    private final Transform scratchLocal = new Transform();
    private final Transform scratchSkinMat = new Transform();
    private final float[] scratchNm = new float[9];
    private float[] accPos;
    private float[] accNorm;
    private float[] accWeight;
    private VertexBuffer cachedOut;
    private VertexArray cachedPosArr;
    private VertexArray cachedNormArr;
    private int cachedVertexCount;
    private boolean cachedHasNormals;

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
            int[] nbi = new int[next];
            System.arraycopy(bones, 0, nb, 0, boneEntryCount);
            System.arraycopy(boneWeights, 0, nw, 0, boneEntryCount);
            System.arraycopy(boneFirstVertex, 0, nf, 0, boneEntryCount);
            System.arraycopy(boneVertexCount, 0, nc, 0, boneEntryCount);
            System.arraycopy(invBindPoses, 0, ni, 0, boneEntryCount);
            System.arraycopy(entryBoneIdx, 0, nbi, 0, boneEntryCount);
            bones = nb;
            boneWeights = nw;
            boneFirstVertex = nf;
            boneVertexCount = nc;
            invBindPoses = ni;
            entryBoneIdx = nbi;
        }
        int uIdx = -1;
        for (int u = 0; u < uniqueBoneCount; u++) {
            if (uniqueBones[u] == bone) {
                uIdx = u;
                break;
            }
        }
        if (uIdx < 0) {
            if (uniqueBoneCount == uniqueBones.length) {
                Node[] nu = new Node[uniqueBones.length * 2];
                System.arraycopy(uniqueBones, 0, nu, 0, uniqueBoneCount);
                uniqueBones = nu;
            }
            uIdx = uniqueBoneCount++;
            uniqueBones[uIdx] = bone;
        }
        bones[boneEntryCount] = bone;
        boneWeights[boneEntryCount] = weight;
        boneFirstVertex[boneEntryCount] = first;
        boneVertexCount[boneEntryCount] = count;
        invBindPoses[boneEntryCount] = new Transform(invBind);
        entryBoneIdx[boneEntryCount] = uIdx;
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

    private static boolean sameMatrix(Transform a, Transform b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null) {
            return false;
        }
        float[] am = a.m;
        float[] bm = b.m;
        for (int k = 0; k < 16; k++) {
            if (am[k] != bm[k]) {
                return false;
            }
        }
        return true;
    }

    /** Evaluates current skeletal pose into a renderable VertexBuffer. */
    VertexBuffer evaluateSkinnedBuffer() {
        if (boneEntryCount == 0 || vertices.positions == null) {
            return vertices;
        }
        int vCount = vertices.positions.vertexCount;
        int vLen3 = vCount * 3;
        boolean hasNormals = vertices.normals != null && vertices.normals.vertexCount >= vCount;

        if (uniqueBoneMats == null || uniqueBoneMats.length < uniqueBoneCount) {
            Transform[] prev = uniqueBoneMats;
            uniqueBoneMats = new Transform[uniqueBoneCount];
            uniqueBoneValid = new boolean[uniqueBoneCount];
            if (prev != null) {
                System.arraycopy(prev, 0, uniqueBoneMats, 0, prev.length);
            }
        }
        for (int u = 0; u < uniqueBoneCount; u++) {
            Transform mat = uniqueBoneMats[u];
            if (mat == null) {
                mat = new Transform();
                uniqueBoneMats[u] = mat;
            }
            Node bone = uniqueBones[u];
            boolean ok = bone.getDescendantTransformTo(this, mat, scratchLocal);
            if (!ok) {
                ok = bone.getTransformTo(this, mat);
            }
            uniqueBoneValid[u] = ok;
        }

        if (accPos == null || accPos.length < vLen3) {
            accPos = new float[vLen3];
            accWeight = new float[vCount];
        } else {
            for (int i = 0; i < vLen3; i++) accPos[i] = 0.0f;
            for (int i = 0; i < vCount; i++) accWeight[i] = 0.0f;
        }
        if (hasNormals) {
            if (accNorm == null || accNorm.length < vLen3) {
                accNorm = new float[vLen3];
            } else {
                for (int i = 0; i < vLen3; i++) accNorm[i] = 0.0f;
            }
        }

        byte[] posBytes = vertices.positions.byteValues;
        short[] posShorts = vertices.positions.shortValues;
        float posScale = vertices.posScale;
        float posBiasX = vertices.posBias[0];
        float posBiasY = vertices.posBias[1];
        float posBiasZ = vertices.posBias[2];
        byte[] normBytes = hasNormals ? vertices.normals.byteValues : null;
        short[] normShorts = hasNormals ? vertices.normals.shortValues : null;

        float[] sm = scratchSkinMat.m;
        float[] nm = scratchNm;
        int prevBoneIdx = -1;
        Transform prevInvBind = null;

        for (int i = 0; i < boneEntryCount; i++) {
            int bIdx = entryBoneIdx[i];
            if (!uniqueBoneValid[bIdx]) {
                continue;
            }
            Transform invBind = invBindPoses[i];
            if (bIdx != prevBoneIdx || !sameMatrix(invBind, prevInvBind)) {
                scratchSkinMat.set(uniqueBoneMats[bIdx]);
                scratchSkinMat.postMultiply(invBind);
                if (hasNormals) {
                    computeNormalMatrix3x3(sm, nm);
                }
                prevBoneIdx = bIdx;
                prevInvBind = invBind;
            }
            float m0 = sm[0], m1 = sm[1], m2 = sm[2], m3 = sm[3];
            float m4 = sm[4], m5 = sm[5], m6 = sm[6], m7 = sm[7];
            float m8 = sm[8], m9 = sm[9], m10 = sm[10], m11 = sm[11];
            float nm0 = 0.0f, nm1 = 0.0f, nm2 = 0.0f;
            float nm3 = 0.0f, nm4 = 0.0f, nm5 = 0.0f;
            float nm6 = 0.0f, nm7 = 0.0f, nm8 = 0.0f;
            if (hasNormals) {
                nm0 = nm[0]; nm1 = nm[1]; nm2 = nm[2];
                nm3 = nm[3]; nm4 = nm[4]; nm5 = nm[5];
                nm6 = nm[6]; nm7 = nm[7]; nm8 = nm[8];
            }
            float w = (float) boneWeights[i];
            int first = boneFirstVertex[i];
            int end = Math.min(vCount, first + boneVertexCount[i]);
            for (int v = first; v < end; v++) {
                int o = v * 3;
                float px, py, pz;
                if (posBytes != null) {
                    px = posBytes[o] * posScale + posBiasX;
                    py = posBytes[o + 1] * posScale + posBiasY;
                    pz = posBytes[o + 2] * posScale + posBiasZ;
                } else {
                    px = posShorts[o] * posScale + posBiasX;
                    py = posShorts[o + 1] * posScale + posBiasY;
                    pz = posShorts[o + 2] * posScale + posBiasZ;
                }
                accPos[o]     += (m0 * px + m1 * py + m2 * pz + m3) * w;
                accPos[o + 1] += (m4 * px + m5 * py + m6 * pz + m7) * w;
                accPos[o + 2] += (m8 * px + m9 * py + m10 * pz + m11) * w;
                if (hasNormals) {
                    float nx, ny, nz;
                    if (normBytes != null) {
                        nx = normBytes[o];
                        ny = normBytes[o + 1];
                        nz = normBytes[o + 2];
                    } else {
                        nx = normShorts[o];
                        ny = normShorts[o + 1];
                        nz = normShorts[o + 2];
                    }
                    accNorm[o]     += (nm0 * nx + nm1 * ny + nm2 * nz) * w;
                    accNorm[o + 1] += (nm3 * nx + nm4 * ny + nm5 * nz) * w;
                    accNorm[o + 2] += (nm6 * nx + nm7 * ny + nm8 * nz) * w;
                }
                accWeight[v] += w;
            }
        }

        // Normalize weighted positions and quantize into short VertexArray with tight scale/bias.
        float maxAbs = 0.001f;
        for (int v = 0; v < vCount; v++) {
            int o = v * 3;
            float aw = accWeight[v];
            if (aw > 0.0f) {
                float inv = 1.0f / aw;
                accPos[o] *= inv;
                accPos[o + 1] *= inv;
                accPos[o + 2] *= inv;
            } else if (posBytes != null) {
                accPos[o] = posBytes[o] * posScale + posBiasX;
                accPos[o + 1] = posBytes[o + 1] * posScale + posBiasY;
                accPos[o + 2] = posBytes[o + 2] * posScale + posBiasZ;
            } else {
                accPos[o] = posShorts[o] * posScale + posBiasX;
                accPos[o + 1] = posShorts[o + 1] * posScale + posBiasY;
                accPos[o + 2] = posShorts[o + 2] * posScale + posBiasZ;
            }
            float ax = accPos[o];
            float ay = accPos[o + 1];
            float az = accPos[o + 2];
            if (ax < 0.0f) ax = -ax;
            if (ay < 0.0f) ay = -ay;
            if (az < 0.0f) az = -az;
            if (ax > maxAbs) maxAbs = ax;
            if (ay > maxAbs) maxAbs = ay;
            if (az > maxAbs) maxAbs = az;
        }

        if (cachedOut == null || cachedVertexCount != vCount || cachedHasNormals != hasNormals) {
            cachedOut = new VertexBuffer();
            cachedPosArr = new VertexArray(vCount, 3, 2);
            cachedOut.positions = cachedPosArr;
            if (hasNormals) {
                cachedNormArr = new VertexArray(vCount, 3, 1);
                cachedOut.normals = cachedNormArr;
            } else {
                cachedNormArr = null;
                cachedOut.normals = null;
            }
            cachedVertexCount = vCount;
            cachedHasNormals = hasNormals;
        }

        float scale = maxAbs / 32767.0f;
        float invScale = 1.0f / scale;
        short[] packed = cachedPosArr.shortValues;
        for (int i = 0; i < vLen3; i++) {
            int q = (int) Math.floor(accPos[i] * invScale + 0.5f);
            if (q < -32767) q = -32767;
            else if (q > 32767) q = 32767;
            packed[i] = (short) q;
        }
        cachedOut.posScale = scale;
        cachedOut.posBias[0] = 0.0f;
        cachedOut.posBias[1] = 0.0f;
        cachedOut.posBias[2] = 0.0f;

        // Sync non-skinned attributes from source VertexBuffer without allocating a duplicate.
        cachedOut.defaultColor = vertices.defaultColor;
        cachedOut.colors = vertices.colors;
        for (int t = 0; t < VertexBuffer.MAX_TEX_UNITS; t++) {
            cachedOut.texCoords[t] = vertices.texCoords[t];
            cachedOut.texScale[t] = vertices.texScale[t];
            cachedOut.texBias[t][0] = vertices.texBias[t][0];
            cachedOut.texBias[t][1] = vertices.texBias[t][1];
            cachedOut.texBias[t][2] = vertices.texBias[t][2];
        }

        if (hasNormals) {
            byte[] packedNorm = cachedNormArr.byteValues;
            for (int v = 0; v < vCount; v++) {
                int o = v * 3;
                float nx, ny, nz;
                if (accWeight[v] > 0.0f) {
                    nx = accNorm[o];
                    ny = accNorm[o + 1];
                    nz = accNorm[o + 2];
                } else if (normBytes != null) {
                    nx = normBytes[o];
                    ny = normBytes[o + 1];
                    nz = normBytes[o + 2];
                } else {
                    nx = normShorts[o];
                    ny = normShorts[o + 1];
                    nz = normShorts[o + 2];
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
                } else {
                    packedNorm[o] = 0;
                    packedNorm[o + 1] = 0;
                    packedNorm[o + 2] = 0;
                }
            }
        }
        return cachedOut;
    }
}
