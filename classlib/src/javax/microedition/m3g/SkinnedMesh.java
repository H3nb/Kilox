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

    public int getBoneVertices(Node bone, int[] indices, float[] weights) {
        if (bone == null) {
            throw new NullPointerException();
        }
        int total = 0;
        for (int i = 0; i < boneEntryCount; i++) {
            if (bones[i] == bone) {
                total += boneVertexCount[i];
            }
        }
        if (indices != null || weights != null) {
            if ((indices != null && indices.length < total) || (weights != null && weights.length < total)) {
                throw new IllegalArgumentException();
            }
            int pos = 0;
            for (int i = 0; i < boneEntryCount; i++) {
                if (bones[i] == bone) {
                    int first = boneFirstVertex[i];
                    int count = boneVertexCount[i];
                    for (int k = 0; k < count; k++) {
                        int v = first + k;
                        if (indices != null) indices[pos] = v;
                        if (weights != null) weights[pos] = (float) boneWeights[i];
                        pos++;
                    }
                }
            }
        }
        return total;
    }

    /** Evaluates current skeletal pose into a renderable VertexBuffer. */
    VertexBuffer evaluateSkinnedBuffer() {
        if (boneEntryCount == 0 || vertices.positions == null) {
            return vertices;
        }
        int vCount = vertices.positions.vertexCount;
        float[] accPos = new float[vCount * 3];
        float[] accWeight = new float[vCount];

        Transform boneToMesh = new Transform();
        Transform skinMat = new Transform();
        float[] pt = new float[4];

        for (int i = 0; i < boneEntryCount; i++) {
            if (!bones[i].getTransformTo(this, boneToMesh)) {
                continue;
            }
            skinMat.set(boneToMesh);
            skinMat.postMultiply(invBindPoses[i]);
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
            int q = (int) (accPos[i] * invScale);
            if (q < -32767) q = -32767;
            if (q > 32767) q = 32767;
            packed[i] = (short) q;
        }

        VertexArray skinnedPos = new VertexArray(vCount, 3, 2);
        skinnedPos.set(0, vCount, packed);

        VertexBuffer out = (VertexBuffer) vertices.duplicate();
        out.setPositions(skinnedPos, scale, null);
        return out;
    }
}
