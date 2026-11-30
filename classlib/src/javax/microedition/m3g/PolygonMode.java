// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 PolygonMode rasterization state. */
public class PolygonMode extends Object3D {
    public static final int CULL_BACK = 160;
    public static final int CULL_FRONT = 161;
    public static final int CULL_NONE = 162;
    public static final int SHADE_FLAT = 164;
    public static final int SHADE_SMOOTH = 165;
    public static final int WINDING_CCW = 168;
    public static final int WINDING_CW = 169;

    private int culling = CULL_BACK;
    private int shading = SHADE_SMOOTH;
    private int winding = WINDING_CCW;
    private boolean twoSidedLighting;
    private boolean localCameraLighting;
    private boolean perspectiveCorrection;

    public PolygonMode() {}

    Object3D duplicateImpl() {
        PolygonMode copy = new PolygonMode();
        copy.culling = this.culling;
        copy.shading = this.shading;
        copy.winding = this.winding;
        copy.twoSidedLighting = this.twoSidedLighting;
        copy.localCameraLighting = this.localCameraLighting;
        copy.perspectiveCorrection = this.perspectiveCorrection;
        return copy;
    }

    public void setCulling(int mode) {
        if (mode != CULL_BACK && mode != CULL_FRONT && mode != CULL_NONE) {
            throw new IllegalArgumentException();
        }
        this.culling = mode;
    }

    public int getCulling() {
        return culling;
    }

    public void setWinding(int mode) {
        if (mode != WINDING_CCW && mode != WINDING_CW) {
            throw new IllegalArgumentException();
        }
        this.winding = mode;
    }

    public int getWinding() {
        return winding;
    }

    public void setShading(int mode) {
        if (mode != SHADE_FLAT && mode != SHADE_SMOOTH) {
            throw new IllegalArgumentException();
        }
        this.shading = mode;
    }

    public int getShading() {
        return shading;
    }

    public void setTwoSidedLightingEnable(boolean enable) {
        this.twoSidedLighting = enable;
    }

    public boolean isTwoSidedLightingEnabled() {
        return twoSidedLighting;
    }

    public void setLocalCameraLightingEnable(boolean enable) {
        this.localCameraLighting = enable;
    }

    public boolean isLocalCameraLightingEnabled() {
        return localCameraLighting;
    }

    public void setPerspectiveCorrectionEnable(boolean enable) {
        this.perspectiveCorrection = enable;
    }

    public boolean isPerspectiveCorrectionEnabled() {
        return perspectiveCorrection;
    }
}
