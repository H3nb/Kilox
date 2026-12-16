// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Transformable base class. */
public abstract class Transformable extends Object3D {
    private float tx, ty, tz;
    private float sx = 1.0f, sy = 1.0f, sz = 1.0f;
    private float rotAngle;
    private float rotX = 0.0f, rotY = 0.0f, rotZ = 1.0f;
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
        double trace = m[0] + m[5] + m[10];
        double cosAngle = (trace - 1.0) * 0.5;
        if (cosAngle >= 1.0) {
            rotAngle = 0.0f;
            rotX = 0.0f;
            rotY = 0.0f;
            rotZ = 1.0f;
            return;
        }
        if (cosAngle <= -1.0) {
            rotAngle = 180.0f;
            double xx = Math.max(0.0, (m[0] + 1.0) * 0.5);
            double yy = Math.max(0.0, (m[5] + 1.0) * 0.5);
            double zz = Math.max(0.0, (m[10] + 1.0) * 0.5);
            rotX = (float) Math.sqrt(xx);
            rotY = (float) Math.sqrt(yy);
            rotZ = (float) Math.sqrt(zz);
            return;
        }
        double sinAngle = Math.sqrt(Math.max(0.0, 1.0 - cosAngle * cosAngle));
        double ax = (m[9] - m[6]) / (2.0 * sinAngle);
        double ay = (m[2] - m[8]) / (2.0 * sinAngle);
        double az = (m[4] - m[1]) / (2.0 * sinAngle);
        // Approximate acos using atan2-free series via half-angle identity:
        // angle = 2 * atan(sin / (1 + cos)) not needed since sin & cos give exact quadrant.
        double rad = acosApprox(cosAngle);
        rotAngle = (float) Math.toDegrees(rad);
        rotX = (float) ax;
        rotY = (float) ay;
        rotZ = (float) az;
    }

    private static double acosApprox(double x) {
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
            // Convert quaternion (qx, qy, qz, qw) directly to axis-angle without allocating a Transform.
            double qx = values[0];
            double qy = values[1];
            double qz = values[2];
            double qw = values[3];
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
    }
}
