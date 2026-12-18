// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Fog state. */
public class Fog extends Object3D {
    public static final int EXPONENTIAL = 80;
    public static final int LINEAR = 81;

    private int mode = LINEAR;
    private int color;
    private float density = 1.0f;
    private float near = 0.0f;
    private float far = 1.0f;

    public Fog() {}

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.COLOR) color = animatedRgb(values);
        else super.applyAnimatedProperty(property, values);
    }

    Object3D duplicateImpl() {
        Fog copy = new Fog();
        copy.mode = this.mode;
        copy.color = this.color;
        copy.density = this.density;
        copy.near = this.near;
        copy.far = this.far;
        return copy;
    }

    public void setMode(int mode) {
        if (mode != EXPONENTIAL && mode != LINEAR) {
            throw new IllegalArgumentException();
        }
        this.mode = mode;
    }

    public int getMode() {
        return mode;
    }

    public void setLinear(float near, float far) {
        this.near = near;
        this.far = far;
    }

    public float getNearDistance() {
        return near;
    }

    public float getFarDistance() {
        return far;
    }

    public void setDensity(float density) {
        if (density < 0.0f) {
            throw new IllegalArgumentException();
        }
        this.density = density;
    }

    public float getDensity() {
        return density;
    }

    public void setColor(int RGB) {
        this.color = RGB & 0x00ffffff;
    }

    public int getColor() {
        return color;
    }
}
