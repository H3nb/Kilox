// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 CompositingMode blending and depth state. */
public class CompositingMode extends Object3D {
    public static final int ALPHA = 64;
    public static final int ALPHA_ADD = 65;
    public static final int MODULATE = 66;
    public static final int MODULATE_X2 = 67;
    public static final int REPLACE = 68;

    private int blending = REPLACE;
    private float alphaThreshold;
    private float depthOffsetFactor;
    private float depthOffsetUnits;
    private boolean depthTest = true;
    private boolean depthWrite = true;
    private boolean colorWrite = true;
    private boolean alphaWrite = true;

    public CompositingMode() {}

    Object3D duplicateImpl() {
        CompositingMode copy = new CompositingMode();
        copy.blending = this.blending;
        copy.alphaThreshold = this.alphaThreshold;
        copy.depthOffsetFactor = this.depthOffsetFactor;
        copy.depthOffsetUnits = this.depthOffsetUnits;
        copy.depthTest = this.depthTest;
        copy.depthWrite = this.depthWrite;
        copy.colorWrite = this.colorWrite;
        copy.alphaWrite = this.alphaWrite;
        return copy;
    }

    public void setBlending(int mode) {
        if (mode < ALPHA || mode > REPLACE) {
            throw new IllegalArgumentException();
        }
        this.blending = mode;
    }

    public int getBlending() {
        return blending;
    }

    public void setAlphaThreshold(float threshold) {
        if (threshold < 0.0f || threshold > 1.0f) {
            throw new IllegalArgumentException();
        }
        this.alphaThreshold = threshold;
    }

    public float getAlphaThreshold() {
        return alphaThreshold;
    }

    public void setAlphaWriteEnable(boolean enable) {
        this.alphaWrite = enable;
    }

    public boolean isAlphaWriteEnabled() {
        return alphaWrite;
    }

    public void setColorWriteEnable(boolean enable) {
        this.colorWrite = enable;
    }

    public boolean isColorWriteEnabled() {
        return colorWrite;
    }

    public void setDepthWriteEnable(boolean enable) {
        this.depthWrite = enable;
    }

    public boolean isDepthWriteEnabled() {
        return depthWrite;
    }

    public void setDepthTestEnable(boolean enable) {
        this.depthTest = enable;
    }

    public boolean isDepthTestEnabled() {
        return depthTest;
    }

    public void setDepthOffset(float factor, float units) {
        this.depthOffsetFactor = factor;
        this.depthOffsetUnits = units;
    }

    public float getDepthOffsetFactor() {
        return depthOffsetFactor;
    }

    public float getDepthOffsetUnits() {
        return depthOffsetUnits;
    }
}
