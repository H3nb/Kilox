// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 VertexBuffer attribute container. */
public class VertexBuffer extends Object3D {
    static final int MAX_TEX_UNITS = 2;

    VertexArray positions;
    float posScale = 1.0f;
    final float[] posBias = new float[3];

    VertexArray normals;
    VertexArray colors;
    int defaultColor = 0xffffffff;

    final VertexArray[] texCoords = new VertexArray[MAX_TEX_UNITS];
    final float[] texScale = new float[] { 1.0f, 1.0f };
    final float[][] texBias = new float[][] { new float[3], new float[3] };

    public VertexBuffer() {}

    void applyAnimatedProperty(int property, float[] values) {
        defaultColor = animatedArgb(defaultColor, property, values);
    }

    Object3D duplicateImpl() {
        VertexBuffer copy = new VertexBuffer();
        copy.positions = this.positions;
        copy.posScale = this.posScale;
        System.arraycopy(this.posBias, 0, copy.posBias, 0, 3);
        copy.normals = this.normals;
        copy.colors = this.colors;
        copy.defaultColor = this.defaultColor;
        for (int i = 0; i < MAX_TEX_UNITS; i++) {
            copy.texCoords[i] = this.texCoords[i];
            copy.texScale[i] = this.texScale[i];
            System.arraycopy(this.texBias[i], 0, copy.texBias[i], 0, 3);
        }
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = 0;
        if (positions != null) {
            if (references != null) references[count] = positions;
            count++;
        }
        if (normals != null) {
            if (references != null) references[count] = normals;
            count++;
        }
        if (colors != null) {
            if (references != null) references[count] = colors;
            count++;
        }
        for (int i = 0; i < MAX_TEX_UNITS; i++) {
            if (texCoords[i] != null) {
                if (references != null) references[count] = texCoords[i];
                count++;
            }
        }
        return count;
    }

    public int getVertexCount() {
        if (positions != null) return positions.getVertexCount();
        if (normals != null) return normals.getVertexCount();
        if (colors != null) return colors.getVertexCount();
        for (int i = 0; i < MAX_TEX_UNITS; i++) {
            if (texCoords[i] != null) return texCoords[i].getVertexCount();
        }
        return 0;
    }

    private void checkVertexCount(VertexArray incoming, VertexArray replaced) {
        if (incoming == null) {
            return;
        }
        int existing = 0;
        if (positions != null && positions != replaced) existing = positions.getVertexCount();
        else if (normals != null && normals != replaced) existing = normals.getVertexCount();
        else if (colors != null && colors != replaced) existing = colors.getVertexCount();
        else {
            for (int i = 0; i < MAX_TEX_UNITS; i++) {
                if (texCoords[i] != null && texCoords[i] != replaced) {
                    existing = texCoords[i].getVertexCount();
                    break;
                }
            }
        }
        if (existing != 0 && existing != incoming.getVertexCount()) {
            throw new IllegalArgumentException();
        }
    }

    public void setPositions(VertexArray positions, float scale, float[] bias) {
        if (positions != null) {
            if (positions.getComponentCount() != 3) {
                throw new IllegalArgumentException();
            }
            if (bias != null && bias.length < 3) {
                throw new IllegalArgumentException();
            }
            checkVertexCount(positions, this.positions);
        }
        this.positions = positions;
        this.posScale = scale;
        if (bias != null) {
            this.posBias[0] = bias[0];
            this.posBias[1] = bias[1];
            this.posBias[2] = bias[2];
        } else {
            this.posBias[0] = 0.0f;
            this.posBias[1] = 0.0f;
            this.posBias[2] = 0.0f;
        }
    }

    public VertexArray getPositions(float[] scaleBias) {
        if (scaleBias != null) {
            if (scaleBias.length < 4) {
                throw new IllegalArgumentException();
            }
            scaleBias[0] = posScale;
            scaleBias[1] = posBias[0];
            scaleBias[2] = posBias[1];
            scaleBias[3] = posBias[2];
        }
        return positions;
    }

    public void setNormals(VertexArray normals) {
        if (normals != null) {
            if (normals.getComponentCount() != 3) {
                throw new IllegalArgumentException();
            }
            checkVertexCount(normals, this.normals);
        }
        this.normals = normals;
    }

    public VertexArray getNormals() {
        return normals;
    }

    public void setColors(VertexArray colors) {
        if (colors != null) {
            int comps = colors.getComponentCount();
            if ((comps != 3 && comps != 4) || colors.getComponentType() != 1) {
                throw new IllegalArgumentException();
            }
            checkVertexCount(colors, this.colors);
        }
        this.colors = colors;
    }

    public VertexArray getColors() {
        return colors;
    }

    public void setDefaultColor(int ARGB) {
        this.defaultColor = ARGB;
    }

    public int getDefaultColor() {
        return defaultColor;
    }

    public void setTexCoords(int index, VertexArray texCoords, float scale, float[] bias) {
        if (index < 0 || index >= MAX_TEX_UNITS) {
            throw new IndexOutOfBoundsException();
        }
        if (texCoords != null) {
            int comps = texCoords.getComponentCount();
            if (comps != 2 && comps != 3) {
                throw new IllegalArgumentException();
            }
            if (bias != null && bias.length < comps) {
                throw new IllegalArgumentException();
            }
            checkVertexCount(texCoords, this.texCoords[index]);
        }
        this.texCoords[index] = texCoords;
        this.texScale[index] = scale;
        if (bias != null) {
            this.texBias[index][0] = bias[0];
            this.texBias[index][1] = bias[1];
            this.texBias[index][2] = (texCoords != null && texCoords.getComponentCount() == 3) ? bias[2] : 0.0f;
        } else {
            this.texBias[index][0] = 0.0f;
            this.texBias[index][1] = 0.0f;
            this.texBias[index][2] = 0.0f;
        }
    }

    public VertexArray getTexCoords(int index, float[] scaleBias) {
        if (index < 0 || index >= MAX_TEX_UNITS) {
            throw new IndexOutOfBoundsException();
        }
        VertexArray arr = texCoords[index];
        if (scaleBias != null) {
            int comps = arr != null ? arr.getComponentCount() : 2;
            if (scaleBias.length < comps + 1) {
                throw new IllegalArgumentException();
            }
            scaleBias[0] = texScale[index];
            scaleBias[1] = texBias[index][0];
            scaleBias[2] = texBias[index][1];
            if (comps == 3) {
                scaleBias[3] = texBias[index][2];
            }
        }
        return arr;
    }
}
