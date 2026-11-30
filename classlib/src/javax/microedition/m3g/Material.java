// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Material surface lighting properties. */
public class Material extends Object3D {
    public static final int AMBIENT = 1024;
    public static final int DIFFUSE = 2048;
    public static final int EMISSIVE = 4096;
    public static final int SPECULAR = 8192;

    private int ambientColor = 0x00333333;
    private int diffuseColor = 0xffcccccc;
    private int emissiveColor = 0x00000000;
    private int specularColor = 0x00000000;
    private float shininess = 0.0f;
    private boolean vertexColorTracking;

    public Material() {}

    Object3D duplicateImpl() {
        Material copy = new Material();
        copy.ambientColor = this.ambientColor;
        copy.diffuseColor = this.diffuseColor;
        copy.emissiveColor = this.emissiveColor;
        copy.specularColor = this.specularColor;
        copy.shininess = this.shininess;
        copy.vertexColorTracking = this.vertexColorTracking;
        return copy;
    }

    public void setColor(int target, int ARGB) {
        if ((target & ~(AMBIENT | DIFFUSE | EMISSIVE | SPECULAR)) != 0 || target == 0) {
            throw new IllegalArgumentException();
        }
        if ((target & AMBIENT) != 0) {
            ambientColor = ARGB & 0x00ffffff;
        }
        if ((target & DIFFUSE) != 0) {
            diffuseColor = ARGB;
        }
        if ((target & EMISSIVE) != 0) {
            emissiveColor = ARGB & 0x00ffffff;
        }
        if ((target & SPECULAR) != 0) {
            specularColor = ARGB & 0x00ffffff;
        }
    }

    public int getColor(int target) {
        switch (target) {
            case AMBIENT:
                return ambientColor;
            case DIFFUSE:
                return diffuseColor;
            case EMISSIVE:
                return emissiveColor;
            case SPECULAR:
                return specularColor;
            default:
                throw new IllegalArgumentException();
        }
    }

    public void setShininess(float shininess) {
        if (shininess < 0.0f || shininess > 128.0f) {
            throw new IllegalArgumentException();
        }
        this.shininess = shininess;
    }

    public float getShininess() {
        return shininess;
    }

    public void setVertexColorTrackingEnable(boolean enable) {
        this.vertexColorTracking = enable;
    }

    public boolean isVertexColorTrackingEnabled() {
        return vertexColorTracking;
    }
}
