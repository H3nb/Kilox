// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class Effect3D {
    public static final int NORMAL_SHADING = 0, TOON_SHADING = 1;
    private Light light;
    private Texture sphere;
    private int shading, threshold, high, low;
    private boolean transparency;

    public Effect3D() { this(null, NORMAL_SHADING, true, null); }
    public Effect3D(Light light, int shading, boolean transparency, Texture sphere) {
        setLight(light);
        setShadingType(shading);
        setTransparency(transparency);
        setSphereTexture(sphere);
    }
    public final Light getLight() { return light; }
    public final void setLight(Light value) { light = value; }
    public final int getShading() { return getShadingType(); }
    public final int getShadingType() { return shading; }
    public final void setShading(int value) { setShadingType(value); }
    public final void setShadingType(int value) {
        if (value != NORMAL_SHADING && value != TOON_SHADING) throw new IllegalArgumentException();
        shading = value;
    }
    public final int getThreshold() { return getToonThreshold(); }
    public final int getToonThreshold() { return threshold; }
    public final int getThresholdHigh() { return getToonHigh(); }
    public final int getToonHigh() { return high; }
    public final int getThresholdLow() { return getToonLow(); }
    public final int getToonLow() { return low; }
    public final void setThreshold(int threshold, int high, int low) { setToonParams(threshold, high, low); }
    public final void setToonParams(int threshold, int high, int low) {
        if ((threshold | high | low) >>> 8 != 0) throw new IllegalArgumentException();
        this.threshold = threshold;
        this.high = high;
        this.low = low;
    }
    public final boolean isSemiTransparentEnabled() { return isTransparency(); }
    public final boolean isTransparency() { return transparency; }
    public final void setSemiTransparentEnabled(boolean value) { setTransparency(value); }
    public final void setTransparency(boolean value) { transparency = value; }
    public final Texture getSphereMap() { return getSphereTexture(); }
    public final Texture getSphereTexture() { return sphere; }
    public final void setSphereMap(Texture value) { setSphereTexture(value); }
    public final void setSphereTexture(Texture value) {
        if (value != null && (value.forModel || value.bitmap == null)) throw new IllegalArgumentException();
        sphere = value;
    }

    final void write(int[] state) {
        state[21] = transparency ? 1 : 0;
        state[22] = shading;
        state[23] = threshold;
        state[24] = high;
        state[25] = low;
        if (light != null) {
            Vector3D vector = light.getParallelLightDirection();
            state[26] = 1;
            state[27] = vector.x;
            state[28] = vector.y;
            state[29] = vector.z;
            state[30] = light.getParallelLightIntensity();
            state[31] = light.getAmbientIntensity();
        }
    }
}
