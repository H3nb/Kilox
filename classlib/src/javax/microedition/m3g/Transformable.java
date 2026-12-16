// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Transformable base class. */
public abstract class Transformable extends Object3D {
    float tx, ty, tz;
    private float sx = 1.0f, sy = 1.0f, sz = 1.0f;
    float rotAngle;
    float rotX = 0.0f, rotY = 0.0f, rotZ = 1.0f;
    private Transform genericTransform;

    Transformable() {}

    void copyTransformableTo(Transformable dst) {
        dst.tx = this.tx;
        dst.ty = this.ty;
        dst.tz = this.tz;
        dst.sx = this.sx;
        dst.sy = this.sy;
        dst.sz = this.sz;
        dst.rotAngle = this.rotAngle;
        dst.rotX = this.rotX;
        dst.rotY = this.rotY;
        dst.rotZ = this.rotZ;
        dst.genericTransform = this.genericTransform != null ? new Transform(this.genericTransform) : null;
    }

    public void setOrientation(float angle, float ax, float ay, float az) {
        if (angle != 0.0f && ax == 0.0f && ay == 0.0f && az == 0.0f) {
            throw new IllegalArgumentException();
        }
        this.rotAngle = angle;
        this.rotX = ax;
        this.rotY = ay;
        this.rotZ = az;
    }

    public void preRotate(float angle, float ax, float ay, float az) {
        if (angle == 0.0f) {
            return;
        }
        Transform r = new Transform();
        r.postRotate(angle, ax, ay, az);
        if (rotAngle != 0.0f) {
            r.postRotate(rotAngle, rotX, rotY, rotZ);
        }
        extractAxisAngle(r);
    }

    public void postRotate(float angle, float ax, float ay, float az) {
        if (angle == 0.0f) {
            return;
        }
        Transform r = new Transform();
        if (rotAngle != 0.0f) {
            r.postRotate(rotAngle, rotX, rotY, rotZ);
        }
        r.postRotate(angle, ax, ay, az);
        extractAxisAngle(r);
    }

    private void extractAxisAngle(Transform r) {
        float[] m = r.m;
        setOrientationFromMatrix3x3(
            m[0], m[1], m[2],
            m[4], m[5], m[6],
            m[8], m[9], m[10]
        );
    }

    void setOrientationFromMatrix3x3(
        double m00, double m01, double m02,
        double m10, double m11, double m12,
        double m20, double m21, double m22
    ) {
        // Shepperd's method: singularity-free 3x3 rotation matrix to unit quaternion.
        double trace = m00 + m11 + m22;
        double qx, qy, qz, qw;
        if (trace > 0.0) {
            double s = 2.0 * Math.sqrt(trace + 1.0);
            qw = 0.25 * s;
            qx = (m21 - m12) / s;
            qy = (m02 - m20) / s;
            qz = (m10 - m01) / s;
        } else if (m00 >= m11 && m00 >= m22) {
            double s = 2.0 * Math.sqrt(Math.max(0.0, 1.0 + m00 - m11 - m22));
            qw = (m21 - m12) / s;
            qx = 0.25 * s;
            qy = (m01 + m10) / s;
            qz = (m02 + m20) / s;
        } else if (m11 >= m22) {
            double s = 2.0 * Math.sqrt(Math.max(0.0, 1.0 + m11 - m00 - m22));
            qw = (m02 - m20) / s;
            qx = (m01 + m10) / s;
            qy = 0.25 * s;
            qz = (m12 + m21) / s;
        } else {
            double s = 2.0 * Math.sqrt(Math.max(0.0, 1.0 + m22 - m00 - m11));
            qw = (m10 - m01) / s;
            qx = (m02 + m20) / s;
            qy = (m12 + m21) / s;
            qz = 0.25 * s;
        }
        setOrientationFromQuat(qx, qy, qz, qw);
    }

    void setOrientationFromQuat(double qx, double qy, double qz, double qw) {
        double len = Math.sqrt(qx * qx + qy * qy + qz * qz + qw * qw);
        if (len == 0.0) {
            rotAngle = 0.0f;
            rotX = 0.0f;
            rotY = 0.0f;
            rotZ = 1.0f;
            return;
        }
        double invLen = 1.0 / len;
        double x = qx * invLen;
        double y = qy * invLen;
        double z = qz * invLen;
        double w = qw * invLen;
        if (w < 0.0) {
            x = -x;
            y = -y;
            z = -z;
            w = -w;
        }
        double sinHalf = Math.sqrt(x * x + y * y + z * z);
        if (sinHalf < 1e-7) {
            rotAngle = 0.0f;
            rotX = 0.0f;
            rotY = 0.0f;
            rotZ = 1.0f;
        } else {
            // Keep acosApprox away from cos'(0)=0 by switching to pi/2 - acos(sin) for small angles.
            double halfRad = w > 0.7071067811865476
                ? (Math.PI * 0.5 - acosApprox(sinHalf))
                : acosApprox(w);
            double invSin = 1.0 / sinHalf;
            rotAngle = (float) Math.toDegrees(2.0 * halfRad);
            rotX = (float) (x * invSin);
            rotY = (float) (y * invSin);
            rotZ = (float) (z * invSin);
        }
    }

    static double acosApprox(double x) {
        // CLDC 1.1 Math omits acos; compute via Newton iteration on cos(t) = x.
        double clamped = Math.max(-1.0, Math.min(1.0, x));
        double t = Math.PI * 0.5 * (1.0 - clamped);
        for (int i = 0; i < 6; i++) {
            double s = Math.sin(t);
            if (Math.abs(s) < 1e-12) {
                break;
            }
            t += (Math.cos(t) - clamped) / s;
        }
        return t;
    }

    public void getOrientation(float[] angleAxis) {
        if (angleAxis == null) {
            throw new NullPointerException();
        }
        if (angleAxis.length < 4) {
            throw new IllegalArgumentException();
        }
        angleAxis[0] = rotAngle;
        angleAxis[1] = rotX;
        angleAxis[2] = rotY;
        angleAxis[3] = rotZ;
    }

    public void setScale(float sx, float sy, float sz) {
        this.sx = sx;
        this.sy = sy;
        this.sz = sz;
    }

    public void scale(float sx, float sy, float sz) {
        this.sx *= sx;
        this.sy *= sy;
        this.sz *= sz;
    }

    public void getScale(float[] xyz) {
        if (xyz == null) {
            throw new NullPointerException();
        }
        if (xyz.length < 3) {
            throw new IllegalArgumentException();
        }
        xyz[0] = sx;
        xyz[1] = sy;
        xyz[2] = sz;
    }

    public void setTranslation(float tx, float ty, float tz) {
        this.tx = tx;
        this.ty = ty;
        this.tz = tz;
    }

    public void translate(float tx, float ty, float tz) {
        this.tx += tx;
        this.ty += ty;
        this.tz += tz;
    }

    public void getTranslation(float[] xyz) {
        if (xyz == null) {
            throw new NullPointerException();
        }
        if (xyz.length < 3) {
            throw new IllegalArgumentException();
        }
        xyz[0] = tx;
        xyz[1] = ty;
        xyz[2] = tz;
    }

    public void setTransform(Transform transform) {
        this.genericTransform = transform != null ? new Transform(transform) : null;
    }

    public void getTransform(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        if (genericTransform != null) {
            transform.set(genericTransform);
        } else {
            transform.setIdentity();
        }
    }

    public void getCompositeTransform(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        transform.setIdentity();
        if (tx != 0.0f || ty != 0.0f || tz != 0.0f) {
            transform.postTranslate(tx, ty, tz);
        }
        if (rotAngle != 0.0f) {
            transform.postRotate(rotAngle, rotX, rotY, rotZ);
        }
        if (sx != 1.0f || sy != 1.0f || sz != 1.0f) {
            transform.postScale(sx, sy, sz);
        }
        if (genericTransform != null) {
            transform.postMultiply(genericTransform);
        }
    }

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.TRANSLATION && values.length >= 3) {
            setTranslation(values[0], values[1], values[2]);
        } else if (property == AnimationTrack.SCALE) {
            if (values.length >= 3) {
                setScale(values[0], values[1], values[2]);
            } else if (values.length >= 1) {
                setScale(values[0], values[0], values[0]);
            }
        } else if (property == AnimationTrack.ORIENTATION && values.length >= 4) {
            setOrientationFromQuat(values[0], values[1], values[2], values[3]);
        }
    }
}
