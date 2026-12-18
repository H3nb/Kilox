// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Camera projection node. */
public class Camera extends Node {
    public static final int GENERIC = 48;
    public static final int PARALLEL = 49;
    public static final int PERSPECTIVE = 50;

    private int projectionType = GENERIC;
    private float fovy;
    private float aspectRatio;
    private float near;
    private float far;
    private final Transform genericProjection = new Transform();

    public Camera() {}

    void applyAnimatedProperty(int property, float[] values) {
        // Distances can cross during a single animation update.
        float v = values[0];
        if (projectionType == PERSPECTIVE || property == AnimationTrack.FIELD_OF_VIEW) {
            v = Math.max(Float.MIN_VALUE, v);
        }
        switch (property) {
            case AnimationTrack.FIELD_OF_VIEW:
                // Largest float strictly below 180 degrees.
                fovy = projectionType == PERSPECTIVE ? Math.min(179.99998f, v) : v;
                break;
            case AnimationTrack.NEAR_DISTANCE: near = v; break;
            case AnimationTrack.FAR_DISTANCE: far = v; break;
            default: super.applyAnimatedProperty(property, values);
        }
    }

    Object3D duplicateImpl() {
        Camera copy = new Camera();
        copyNodeTo(copy);
        copy.projectionType = this.projectionType;
        copy.fovy = this.fovy;
        copy.aspectRatio = this.aspectRatio;
        copy.near = this.near;
        copy.far = this.far;
        copy.genericProjection.set(this.genericProjection);
        return copy;
    }

    public void setParallel(float fovy, float aspectRatio, float near, float far) {
        if (fovy <= 0.0f || aspectRatio <= 0.0f || near == far) {
            throw new IllegalArgumentException();
        }
        this.projectionType = PARALLEL;
        this.fovy = fovy;
        this.aspectRatio = aspectRatio;
        this.near = near;
        this.far = far;
    }

    public void setPerspective(float fovy, float aspectRatio, float near, float far) {
        if (fovy <= 0.0f || fovy >= 180.0f || aspectRatio <= 0.0f || near <= 0.0f || far <= 0.0f || near == far) {
            throw new IllegalArgumentException();
        }
        this.projectionType = PERSPECTIVE;
        this.fovy = fovy;
        this.aspectRatio = aspectRatio;
        this.near = near;
        this.far = far;
    }

    public void setGeneric(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        this.projectionType = GENERIC;
        this.genericProjection.set(transform);
    }

    public int getProjection(Transform transform) {
        if (transform != null) {
            if (projectionType == GENERIC) {
                transform.set(genericProjection);
            } else if (projectionType == PERSPECTIVE) {
                float h = (float) Math.tan(Math.toRadians((double) fovy * 0.5));
                float w = h * aspectRatio;
                float d = far - near;
                float[] m = new float[] {
                    1.0f / w, 0.0f,     0.0f,                0.0f,
                    0.0f,     1.0f / h, 0.0f,                0.0f,
                    0.0f,     0.0f,     -(near + far) / d,   -(2.0f * near * far) / d,
                    0.0f,     0.0f,     -1.0f,               0.0f
                };
                transform.set(m);
            } else {
                float h = fovy;
                float w = aspectRatio * h;
                float d = far - near;
                float[] m = new float[] {
                    2.0f / w, 0.0f,     0.0f,      0.0f,
                    0.0f,     2.0f / h, 0.0f,      0.0f,
                    0.0f,     0.0f,     -2.0f / d, -(near + far) / d,
                    0.0f,     0.0f,     0.0f,      1.0f
                };
                transform.set(m);
            }
        }
        return projectionType;
    }

    public int getProjection(float[] params) {
        if (params != null) {
            if (params.length < 4) {
                throw new IllegalArgumentException();
            }
            if (projectionType != GENERIC) {
                params[0] = fovy;
                params[1] = aspectRatio;
                params[2] = near;
                params[3] = far;
            }
        }
        return projectionType;
    }
}
