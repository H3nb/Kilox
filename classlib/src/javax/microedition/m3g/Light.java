// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Light source node. */
public class Light extends Node {
    public static final int AMBIENT = 128;
    public static final int DIRECTIONAL = 129;
    public static final int OMNI = 130;
    public static final int SPOT = 131;

    private int mode = DIRECTIONAL;
    private int color = 0x00ffffff;
    private float intensity = 1.0f;
    private float constantAttenuation = 1.0f;
    private float linearAttenuation = 0.0f;
    private float quadraticAttenuation = 0.0f;
    private float spotAngle = 45.0f;
    private float spotExponent = 0.0f;

    public Light() {}

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.COLOR) color = animatedRgb(values);
        else if (property == AnimationTrack.INTENSITY) intensity = values[0];
        else if (property == AnimationTrack.SPOT_ANGLE) spotAngle = Math.max(0f, Math.min(90f, values[0]));
        else if (property == AnimationTrack.SPOT_EXPONENT) spotExponent = Math.max(0f, Math.min(128f, values[0]));
        else super.applyAnimatedProperty(property, values);
    }

    Object3D duplicateImpl() {
        Light copy = new Light();
        copyNodeTo(copy);
        copy.mode = this.mode;
        copy.color = this.color;
        copy.intensity = this.intensity;
        copy.constantAttenuation = this.constantAttenuation;
        copy.linearAttenuation = this.linearAttenuation;
        copy.quadraticAttenuation = this.quadraticAttenuation;
        copy.spotAngle = this.spotAngle;
        copy.spotExponent = this.spotExponent;
        return copy;
    }

    public void setIntensity(float intensity) {
        this.intensity = intensity;
    }

    public float getIntensity() {
        return intensity;
    }

    public void setColor(int RGB) {
        this.color = RGB & 0x00ffffff;
    }

    public int getColor() {
        return color;
    }

    public void setMode(int mode) {
        if (mode < AMBIENT || mode > SPOT) {
            throw new IllegalArgumentException();
        }
        this.mode = mode;
    }

    public int getMode() {
        return mode;
    }

    public void setSpotAngle(float angle) {
        if (angle < 0.0f || angle > 90.0f) {
            throw new IllegalArgumentException();
        }
        this.spotAngle = angle;
    }

    public float getSpotAngle() {
        return spotAngle;
    }

    public void setSpotExponent(float exponent) {
        if (exponent < 0.0f || exponent > 128.0f) {
            throw new IllegalArgumentException();
        }
        this.spotExponent = exponent;
    }

    public float getSpotExponent() {
        return spotExponent;
    }

    public void setAttenuation(float constant, float linear, float quadratic) {
        if (constant < 0.0f || linear < 0.0f || quadratic < 0.0f
            || (constant == 0.0f && linear == 0.0f && quadratic == 0.0f)) {
            throw new IllegalArgumentException();
        }
        this.constantAttenuation = constant;
        this.linearAttenuation = linear;
        this.quadraticAttenuation = quadratic;
    }

    public float getConstantAttenuation() {
        return constantAttenuation;
    }

    public float getLinearAttenuation() {
        return linearAttenuation;
    }

    public float getQuadraticAttenuation() {
        return quadraticAttenuation;
    }
}
