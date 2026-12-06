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
        if (property == AnimationTrack.MORPH_WEIGHTS) {
            int n = Math.min(values.length, weights.length);
            for (int i = 0; i < n; i++) {
                weights[i] = values[i];
            }
            for (int i = n; i < weights.length; i++) {
                weights[i] = 0.0f;
            }
        } else {
            super.applyAnimatedProperty(property, values);
        }
    }

    /** Evaluates current morph weights: base + sum(w_i * (target_i - base)) for all active attributes. */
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
            int q = (int) Math.floor(outPos[i] * invScale + 0.5f);
            if (q < -32767) q = -32767;
            if (q > 32767) q = 32767;
            packed[i] = (short) q;
        }

        VertexArray morphedPos = new VertexArray(vCount, 3, 2);
        morphedPos.set(0, vCount, packed);
        VertexBuffer out = (VertexBuffer) vertices.duplicate();
        out.setPositions(morphedPos, scale, null);

        // Morph normals if present in base and at least one active target.
        if (vertices.normals != null && vertices.normals.vertexCount >= vCount) {
            boolean anyTargetNormals = false;
            for (int t = 0; t < targets.length; t++) {
                if (weights[t] != 0.0f && targets[t].normals != null && targets[t].normals.vertexCount >= vCount) {
                    anyTargetNormals = true;
                    break;
                }
            }
            if (anyTargetNormals) {
                float[] outNorm = new float[vCount * 3];
                for (int v = 0; v < vCount; v++) {
                    int o = v * 3;
                    outNorm[o] = vertices.normals.getComponentAsFloat(v, 0);
                    outNorm[o + 1] = vertices.normals.getComponentAsFloat(v, 1);
                    outNorm[o + 2] = vertices.normals.getComponentAsFloat(v, 2);
                }
                for (int t = 0; t < targets.length; t++) {
                    float w = weights[t];
                    VertexArray tn = targets[t].normals;
                    if (w == 0.0f || tn == null || tn.vertexCount < vCount) {
                        continue;
                    }
                    for (int v = 0; v < vCount; v++) {
                        int o = v * 3;
                        outNorm[o] += w * (tn.getComponentAsFloat(v, 0) - vertices.normals.getComponentAsFloat(v, 0));
                        outNorm[o + 1] += w * (tn.getComponentAsFloat(v, 1) - vertices.normals.getComponentAsFloat(v, 1));
                        outNorm[o + 2] += w * (tn.getComponentAsFloat(v, 2) - vertices.normals.getComponentAsFloat(v, 2));
                    }
                }
                byte[] packedNorm = new byte[vCount * 3];
                for (int v = 0; v < vCount; v++) {
                    int o = v * 3;
                    float nx = outNorm[o], ny = outNorm[o + 1], nz = outNorm[o + 2];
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
                VertexArray morphedNorm = new VertexArray(vCount, 3, 1);
                morphedNorm.set(0, vCount, packedNorm);
                out.setNormals(morphedNorm);
            }
        }

        // Morph vertex colors if present in base and at least one active target.
        if (vertices.colors != null && vertices.colors.vertexCount >= vCount && vertices.colors.byteValues != null) {
            int cc = vertices.colors.componentCount;
            boolean anyTargetColors = false;
            for (int t = 0; t < targets.length; t++) {
                VertexArray tc = targets[t].colors;
                if (weights[t] != 0.0f && tc != null && tc.vertexCount >= vCount
                    && tc.componentCount == cc && tc.byteValues != null) {
                    anyTargetColors = true;
                    break;
                }
            }
            if (anyTargetColors) {
                float[] outCol = new float[vCount * cc];
                byte[] baseBytes = vertices.colors.byteValues;
                for (int i = 0; i < outCol.length; i++) {
                    outCol[i] = (float) (baseBytes[i] & 0xff);
                }
                for (int t = 0; t < targets.length; t++) {
                    float w = weights[t];
                    VertexArray tc = targets[t].colors;
                    if (w == 0.0f || tc == null || tc.vertexCount < vCount
                        || tc.componentCount != cc || tc.byteValues == null) {
                        continue;
                    }
                    byte[] tb = tc.byteValues;
                    for (int i = 0; i < outCol.length; i++) {
                        outCol[i] += w * ((float) (tb[i] & 0xff) - (float) (baseBytes[i] & 0xff));
                    }
                }
                byte[] packedCol = new byte[vCount * cc];
                for (int i = 0; i < packedCol.length; i++) {
                    int q = (int) Math.floor(outCol[i] + 0.5f);
                    if (q < 0) q = 0;
                    if (q > 255) q = 255;
                    packedCol[i] = (byte) q;
                }
                VertexArray morphedCol = new VertexArray(vCount, cc, 1);
                morphedCol.set(0, vCount, packedCol);
                out.setColors(morphedCol);
            }
        }

        // Morph texture coordinates per unit if present in base and at least one active target.
        for (int u = 0; u < VertexBuffer.MAX_TEX_UNITS; u++) {
            VertexArray baseTc = vertices.texCoords[u];
            if (baseTc == null || baseTc.vertexCount < vCount) {
                continue;
            }
            int tcComps = baseTc.componentCount;
            boolean anyTargetTc = false;
            for (int t = 0; t < targets.length; t++) {
                VertexArray targetTc = targets[t].texCoords[u];
                if (weights[t] != 0.0f && targetTc != null
                    && targetTc.vertexCount >= vCount && targetTc.componentCount == tcComps) {
                    anyTargetTc = true;
                    break;
                }
            }
            if (!anyTargetTc) {
                continue;
            }
            float baseScale = vertices.texScale[u];
            float[] baseBias = vertices.texBias[u];
            float[] outTc = new float[vCount * tcComps];
            for (int v = 0; v < vCount; v++) {
                int o = v * tcComps;
                for (int c = 0; c < tcComps; c++) {
                    outTc[o + c] = baseTc.getComponentAsFloat(v, c) * baseScale + baseBias[c];
                }
            }
            for (int t = 0; t < targets.length; t++) {
                float w = weights[t];
                VertexArray targetTc = targets[t].texCoords[u];
                if (w == 0.0f || targetTc == null
                    || targetTc.vertexCount < vCount || targetTc.componentCount != tcComps) {
                    continue;
                }
                float tScale = targets[t].texScale[u];
                float[] tBias = targets[t].texBias[u];
                for (int v = 0; v < vCount; v++) {
                    int o = v * tcComps;
                    for (int c = 0; c < tcComps; c++) {
                        float bv = baseTc.getComponentAsFloat(v, c) * baseScale + baseBias[c];
                        float tv = targetTc.getComponentAsFloat(v, c) * tScale + tBias[c];
                        outTc[o + c] += w * (tv - bv);
                    }
                }
            }
            float maxTc = 0.001f;
            for (int i = 0; i < outTc.length; i++) {
                maxTc = Math.max(maxTc, Math.abs(outTc[i]));
            }
            float tcScale = maxTc / 32767.0f;
            float invTcScale = 1.0f / tcScale;
            short[] packedTc = new short[vCount * tcComps];
            for (int i = 0; i < packedTc.length; i++) {
                int q = (int) Math.floor(outTc[i] * invTcScale + 0.5f);
                if (q < -32767) q = -32767;
                if (q > 32767) q = 32767;
                packedTc[i] = (short) q;
            }
            VertexArray morphedTc = new VertexArray(vCount, tcComps, 2);
            morphedTc.set(0, vCount, packedTc);
            out.setTexCoords(u, morphedTc, tcScale, null);
        }
        return out;
    }
}
