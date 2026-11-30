// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 MorphingMesh with morph-target vertex blending. */
public class MorphingMesh extends Mesh {
    private final VertexBuffer[] targets;
    private final float[] weights;

    public MorphingMesh(VertexBuffer base, VertexBuffer[] targets, IndexBuffer[] submeshes, Appearance[] appearances) {
        super(base, submeshes, appearances);
        if (targets == null) {
            throw new NullPointerException();
        }
        if (targets.length == 0) {
            throw new IllegalArgumentException();
        }
        this.targets = new VertexBuffer[targets.length];
        for (int i = 0; i < targets.length; i++) {
            if (targets[i] == null) {
                throw new NullPointerException();
            }
            this.targets[i] = targets[i];
        }
        this.weights = new float[targets.length];
    }

    public MorphingMesh(VertexBuffer base, VertexBuffer[] targets, IndexBuffer submesh, Appearance appearance) {
        super(base, submesh, appearance);
        if (targets == null) {
            throw new NullPointerException();
        }
        if (targets.length == 0) {
            throw new IllegalArgumentException();
        }
        this.targets = new VertexBuffer[targets.length];
        for (int i = 0; i < targets.length; i++) {
            if (targets[i] == null) {
                throw new NullPointerException();
            }
            this.targets[i] = targets[i];
        }
        this.weights = new float[targets.length];
    }

    Object3D duplicateImpl() {
        MorphingMesh copy = new MorphingMesh(vertices, targets, submeshes, appearances);
        copyNodeTo(copy);
        System.arraycopy(this.weights, 0, copy.weights, 0, weights.length);
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = super.getReferences(references);
        for (int i = 0; i < targets.length; i++) {
            if (references != null) references[count] = targets[i];
            count++;
        }
        return count;
    }

    public VertexBuffer getMorphTarget(int index) {
        if (index < 0 || index >= targets.length) {
            throw new IndexOutOfBoundsException();
        }
        return targets[index];
    }

    public int getMorphTargetCount() {
        return targets.length;
    }

    public void setWeights(float[] weights) {
        if (weights == null) {
            throw new NullPointerException();
        }
        if (weights.length < this.weights.length) {
            throw new IllegalArgumentException();
        }
        System.arraycopy(weights, 0, this.weights, 0, this.weights.length);
    }

    public void getWeights(float[] weights) {
        if (weights == null) {
            throw new NullPointerException();
        }
        if (weights.length < this.weights.length) {
            throw new IllegalArgumentException();
        }
        System.arraycopy(this.weights, 0, weights, 0, this.weights.length);
    }

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.MORPH_WEIGHTS && values.length >= weights.length) {
            setWeights(values);
        } else {
            super.applyAnimatedProperty(property, values);
        }
    }

    /** Evaluates current morph weights: base + sum(w_i * (target_i - base)). */
    VertexBuffer evaluateMorphedBuffer() {
        if (vertices.positions == null) {
            return vertices;
        }
        boolean anyActive = false;
        for (int i = 0; i < weights.length; i++) {
            if (weights[i] != 0.0f) {
                anyActive = true;
                break;
            }
        }
        if (!anyActive) {
            return vertices;
        }

        int vCount = vertices.positions.vertexCount;
        float[] outPos = new float[vCount * 3];
        for (int v = 0; v < vCount; v++) {
            int o = v * 3;
            outPos[o] = vertices.positions.getComponentAsFloat(v, 0) * vertices.posScale + vertices.posBias[0];
            outPos[o + 1] = vertices.positions.getComponentAsFloat(v, 1) * vertices.posScale + vertices.posBias[1];
            outPos[o + 2] = vertices.positions.getComponentAsFloat(v, 2) * vertices.posScale + vertices.posBias[2];
        }

        for (int t = 0; t < targets.length; t++) {
            float w = weights[t];
            VertexBuffer tb = targets[t];
            if (w == 0.0f || tb.positions == null || tb.positions.vertexCount < vCount) {
                continue;
            }
            for (int v = 0; v < vCount; v++) {
                int o = v * 3;
                float bx = vertices.positions.getComponentAsFloat(v, 0) * vertices.posScale + vertices.posBias[0];
                float by = vertices.positions.getComponentAsFloat(v, 1) * vertices.posScale + vertices.posBias[1];
                float bz = vertices.positions.getComponentAsFloat(v, 2) * vertices.posScale + vertices.posBias[2];
                float tx = tb.positions.getComponentAsFloat(v, 0) * tb.posScale + tb.posBias[0];
                float ty = tb.positions.getComponentAsFloat(v, 1) * tb.posScale + tb.posBias[1];
                float tz = tb.positions.getComponentAsFloat(v, 2) * tb.posScale + tb.posBias[2];
                outPos[o] += w * (tx - bx);
                outPos[o + 1] += w * (ty - by);
                outPos[o + 2] += w * (tz - bz);
            }
        }

        float maxAbs = 0.001f;
        for (int i = 0; i < outPos.length; i++) {
            maxAbs = Math.max(maxAbs, Math.abs(outPos[i]));
        }
        float scale = maxAbs / 32767.0f;
        float invScale = 1.0f / scale;
        short[] packed = new short[vCount * 3];
        for (int i = 0; i < packed.length; i++) {
            int q = (int) (outPos[i] * invScale);
            if (q < -32767) q = -32767;
            if (q > 32767) q = 32767;
            packed[i] = (short) q;
        }

        VertexArray morphedPos = new VertexArray(vCount, 3, 2);
        morphedPos.set(0, vCount, packed);
        VertexBuffer out = (VertexBuffer) vertices.duplicate();
        out.setPositions(morphedPos, scale, null);
        return out;
    }
}
