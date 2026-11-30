// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Appearance state bundle. */
public class Appearance extends Object3D {
    static final int MAX_TEX_UNITS = 2;

    private int layer;
    private PolygonMode polygonMode;
    private CompositingMode compositingMode;
    private Material material;
    private Fog fog;
    private final Texture2D[] textures = new Texture2D[MAX_TEX_UNITS];

    public Appearance() {}

    Object3D duplicateImpl() {
        Appearance copy = new Appearance();
        copy.layer = this.layer;
        copy.polygonMode = this.polygonMode;
        copy.compositingMode = this.compositingMode;
        copy.material = this.material;
        copy.fog = this.fog;
        for (int i = 0; i < MAX_TEX_UNITS; i++) {
            copy.textures[i] = this.textures[i];
        }
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = 0;
        if (polygonMode != null) {
            if (references != null) references[count] = polygonMode;
            count++;
        }
        if (compositingMode != null) {
            if (references != null) references[count] = compositingMode;
            count++;
        }
        if (material != null) {
            if (references != null) references[count] = material;
            count++;
        }
        if (fog != null) {
            if (references != null) references[count] = fog;
            count++;
        }
        for (int i = 0; i < MAX_TEX_UNITS; i++) {
            if (textures[i] != null) {
                if (references != null) references[count] = textures[i];
                count++;
            }
        }
        return count;
    }

    public void setLayer(int layer) {
        if (layer < -63 || layer > 63) {
            throw new IllegalArgumentException();
        }
        this.layer = layer;
    }

    public int getLayer() {
        return layer;
    }

    public void setFog(Fog fog) {
        this.fog = fog;
    }

    public Fog getFog() {
        return fog;
    }

    public void setPolygonMode(PolygonMode polygonMode) {
        this.polygonMode = polygonMode;
    }

    public PolygonMode getPolygonMode() {
        return polygonMode;
    }

    public void setCompositingMode(CompositingMode compositingMode) {
        this.compositingMode = compositingMode;
    }

    public CompositingMode getCompositingMode() {
        return compositingMode;
    }

    public void setTexture(int index, Texture2D texture) {
        if (index < 0 || index >= MAX_TEX_UNITS) {
            throw new IndexOutOfBoundsException();
        }
        this.textures[index] = texture;
    }

    public Texture2D getTexture(int index) {
        if (index < 0 || index >= MAX_TEX_UNITS) {
            throw new IndexOutOfBoundsException();
        }
        return textures[index];
    }

    public void setMaterial(Material material) {
        this.material = material;
    }

    public Material getMaterial() {
        return material;
    }
}
