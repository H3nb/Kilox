// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/**
 * Clean-room JSR-184 M3G 1.1 4x4 row-major matrix transform.
 * Element (row, col) is stored at m[row * 4 + col].
 */
public class Transform {
    final float[] m = new float[16];

    public Transform() {
        setIdentity();
    }

    public Transform(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        System.arraycopy(transform.m, 0, this.m, 0, 16);
    }

    public void setIdentity() {
        for (int i = 0; i < 16; i++) {
            m[i] = 0.0f;
        }
        m[0] = 1.0f;
        m[5] = 1.0f;
        m[10] = 1.0f;
        m[15] = 1.0f;
    }

    public void set(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        System.arraycopy(transform.m, 0, this.m, 0, 16);
    }

    public void set(float[] matrix) {
        if (matrix == null) {
            throw new NullPointerException();
        }
        if (matrix.length < 16) {
            throw new IllegalArgumentException();
        }
        System.arraycopy(matrix, 0, this.m, 0, 16);
    }

    public void get(float[] matrix) {
        if (matrix == null) {
            throw new NullPointerException();
        }
        if (matrix.length < 16) {
            throw new IllegalArgumentException();
        }
        System.arraycopy(this.m, 0, matrix, 0, 16);
    }

    public void invert() {
        float[] a = this.m;
        float a0 = a[0], a1 = a[1], a2 = a[2], a3 = a[3];
        float a4 = a[4], a5 = a[5], a6 = a[6], a7 = a[7];
        float a8 = a[8], a9 = a[9], a10 = a[10], a11 = a[11];
        float a12 = a[12], a13 = a[13], a14 = a[14], a15 = a[15];

        float c00 = a5 * a10 * a15 - a5 * a11 * a14 - a9 * a6 * a15
            + a9 * a7 * a14 + a13 * a6 * a11 - a13 * a7 * a10;
        float c10 = -a4 * a10 * a15 + a4 * a11 * a14 + a8 * a6 * a15
            - a8 * a7 * a14 - a12 * a6 * a11 + a12 * a7 * a10;
        float c20 = a4 * a9 * a15 - a4 * a11 * a13 - a8 * a5 * a15
            + a8 * a7 * a13 + a12 * a5 * a11 - a12 * a7 * a9;
        float c30 = -a4 * a9 * a14 + a4 * a10 * a13 + a8 * a5 * a14
            - a8 * a6 * a13 - a12 * a5 * a10 + a12 * a6 * a9;

        float det = a0 * c00 + a1 * c10 + a2 * c20 + a3 * c30;
        if (det == 0.0f) {
            throw new ArithmeticException();
        }

        float c01 = -a1 * a10 * a15 + a1 * a11 * a14 + a9 * a2 * a15
            - a9 * a3 * a14 - a13 * a2 * a11 + a13 * a3 * a10;
        float c11 = a0 * a10 * a15 - a0 * a11 * a14 - a8 * a2 * a15
            + a8 * a3 * a14 + a12 * a2 * a11 - a12 * a3 * a10;
        float c21 = -a0 * a9 * a15 + a0 * a11 * a13 + a8 * a1 * a15
            - a8 * a3 * a13 - a12 * a1 * a11 + a12 * a3 * a9;
        float c31 = a0 * a9 * a14 - a0 * a10 * a13 - a8 * a1 * a14
            + a8 * a2 * a13 + a12 * a1 * a10 - a12 * a2 * a9;

        float c02 = a1 * a6 * a15 - a1 * a7 * a14 - a5 * a2 * a15
            + a5 * a3 * a14 + a13 * a2 * a7 - a13 * a3 * a6;
        float c12 = -a0 * a6 * a15 + a0 * a7 * a14 + a4 * a2 * a15
            - a4 * a3 * a14 - a12 * a2 * a7 + a12 * a3 * a6;
        float c22 = a0 * a5 * a15 - a0 * a7 * a13 - a4 * a1 * a15
            + a4 * a3 * a13 + a12 * a1 * a7 - a12 * a3 * a5;
        float c32 = -a0 * a5 * a14 + a0 * a6 * a13 + a4 * a1 * a14
            - a4 * a2 * a13 - a12 * a1 * a6 + a12 * a2 * a5;

        float c03 = -a1 * a6 * a11 + a1 * a7 * a10 + a5 * a2 * a11
            - a5 * a3 * a10 - a9 * a2 * a7 + a9 * a3 * a6;
        float c13 = a0 * a6 * a11 - a0 * a7 * a10 - a4 * a2 * a11
            + a4 * a3 * a10 + a8 * a2 * a7 - a8 * a3 * a6;
        float c23 = -a0 * a5 * a11 + a0 * a7 * a9 + a4 * a1 * a11
            - a4 * a3 * a9 - a8 * a1 * a7 + a8 * a3 * a5;
        float c33 = a0 * a5 * a10 - a0 * a6 * a9 - a4 * a1 * a10
            + a4 * a2 * a9 + a8 * a1 * a6 - a8 * a2 * a5;

        float invDet = 1.0f / det;
        a[0] = c00 * invDet;  a[1] = c01 * invDet;  a[2] = c02 * invDet;  a[3] = c03 * invDet;
        a[4] = c10 * invDet;  a[5] = c11 * invDet;  a[6] = c12 * invDet;  a[7] = c13 * invDet;
        a[8] = c20 * invDet;  a[9] = c21 * invDet;  a[10] = c22 * invDet; a[11] = c23 * invDet;
        a[12] = c30 * invDet; a[13] = c31 * invDet; a[14] = c32 * invDet; a[15] = c33 * invDet;
    }

    public void transpose() {
        for (int r = 0; r < 4; r++) {
            for (int c = r + 1; c < 4; c++) {
                int i = r * 4 + c;
                int j = c * 4 + r;
                float tmp = m[i];
                m[i] = m[j];
                m[j] = tmp;
            }
        }
    }

    public void postMultiply(Transform transform) {
        if (transform == null) {
            throw new NullPointerException();
        }
        postMultiplyRaw(transform.m);
    }

    void postMultiplyRaw(float[] rhs) {
        float[] a = this.m;
        float b0 = rhs[0], b1 = rhs[1], b2 = rhs[2], b3 = rhs[3];
        float b4 = rhs[4], b5 = rhs[5], b6 = rhs[6], b7 = rhs[7];
        float b8 = rhs[8], b9 = rhs[9], b10 = rhs[10], b11 = rhs[11];
        float b12 = rhs[12], b13 = rhs[13], b14 = rhs[14], b15 = rhs[15];

        float a0 = a[0], a1 = a[1], a2 = a[2], a3 = a[3];
        float r0 = a0 * b0 + a1 * b4 + a2 * b8 + a3 * b12;
        float r1 = a0 * b1 + a1 * b5 + a2 * b9 + a3 * b13;
        float r2 = a0 * b2 + a1 * b6 + a2 * b10 + a3 * b14;
        float r3 = a0 * b3 + a1 * b7 + a2 * b11 + a3 * b15;

        a0 = a[4]; a1 = a[5]; a2 = a[6]; a3 = a[7];
        float r4 = a0 * b0 + a1 * b4 + a2 * b8 + a3 * b12;
        float r5 = a0 * b1 + a1 * b5 + a2 * b9 + a3 * b13;
        float r6 = a0 * b2 + a1 * b6 + a2 * b10 + a3 * b14;
        float r7 = a0 * b3 + a1 * b7 + a2 * b11 + a3 * b15;

        a0 = a[8]; a1 = a[9]; a2 = a[10]; a3 = a[11];
        float r8 = a0 * b0 + a1 * b4 + a2 * b8 + a3 * b12;
        float r9 = a0 * b1 + a1 * b5 + a2 * b9 + a3 * b13;
        float r10 = a0 * b2 + a1 * b6 + a2 * b10 + a3 * b14;
        float r11 = a0 * b3 + a1 * b7 + a2 * b11 + a3 * b15;

        a0 = a[12]; a1 = a[13]; a2 = a[14]; a3 = a[15];
        float r12 = a0 * b0 + a1 * b4 + a2 * b8 + a3 * b12;
        float r13 = a0 * b1 + a1 * b5 + a2 * b9 + a3 * b13;
        float r14 = a0 * b2 + a1 * b6 + a2 * b10 + a3 * b14;
        float r15 = a0 * b3 + a1 * b7 + a2 * b11 + a3 * b15;

        a[0] = r0;   a[1] = r1;   a[2] = r2;   a[3] = r3;
        a[4] = r4;   a[5] = r5;   a[6] = r6;   a[7] = r7;
        a[8] = r8;   a[9] = r9;   a[10] = r10; a[11] = r11;
        a[12] = r12; a[13] = r13; a[14] = r14; a[15] = r15;
    }

    private void postMultiply3x3(
        float r00, float r01, float r02,
        float r10, float r11, float r12,
        float r20, float r21, float r22
    ) {
        float[] a = this.m;
        for (int o = 0; o < 16; o += 4) {
            float a0 = a[o], a1 = a[o + 1], a2 = a[o + 2];
            a[o]     = a0 * r00 + a1 * r10 + a2 * r20;
            a[o + 1] = a0 * r01 + a1 * r11 + a2 * r21;
            a[o + 2] = a0 * r02 + a1 * r12 + a2 * r22;
        }
    }

    public void postScale(float sx, float sy, float sz) {
        for (int r = 0; r < 4; r++) {
            int o = r * 4;
            m[o] *= sx;
            m[o + 1] *= sy;
            m[o + 2] *= sz;
        }
    }

    public void postTranslate(float tx, float ty, float tz) {
        for (int r = 0; r < 4; r++) {
            int o = r * 4;
            m[o + 3] += m[o] * tx + m[o + 1] * ty + m[o + 2] * tz;
        }
    }

    public void postRotate(float angle, float ax, float ay, float az) {
        if (angle == 0.0f) {
            return;
        }
        double len = Math.sqrt((double) ax * ax + (double) ay * ay + (double) az * az);
        if (len == 0.0) {
            throw new IllegalArgumentException();
        }
        float x = (float) (ax / len);
        float y = (float) (ay / len);
        float z = (float) (az / len);
        double rad = Math.toRadians((double) angle);
        float s = (float) Math.sin(rad);
        float c = (float) Math.cos(rad);
        float t = 1.0f - c;

        postMultiply3x3(
            t * x * x + c,     t * x * y - s * z, t * x * z + s * y,
            t * x * y + s * z, t * y * y + c,     t * y * z - s * x,
            t * x * z - s * y, t * y * z + s * x, t * z * z + c
        );
    }

    public void postRotateQuat(float qx, float qy, float qz, float qw) {
        double len = Math.sqrt((double) qx * qx + (double) qy * qy + (double) qz * qz + (double) qw * qw);
        if (len == 0.0) {
            throw new IllegalArgumentException();
        }
        float x = (float) (qx / len);
        float y = (float) (qy / len);
        float z = (float) (qz / len);
        float w = (float) (qw / len);
        float xx = x * x, yy = y * y, zz = z * z;
        float xy = x * y, xz = x * z, yz = y * z;
        float wx = w * x, wy = w * y, wz = w * z;

        postMultiply3x3(
            1.0f - 2.0f * (yy + zz), 2.0f * (xy - wz),        2.0f * (xz + wy),
            2.0f * (xy + wz),        1.0f - 2.0f * (xx + zz), 2.0f * (yz - wx),
            2.0f * (xz - wy),        2.0f * (yz + wx),        1.0f - 2.0f * (xx + yy)
        );
    }

    public void transform(float[] vectors) {
        if (vectors == null) {
            throw new NullPointerException();
        }
        if ((vectors.length & 3) != 0) {
            throw new IllegalArgumentException();
        }
        for (int i = 0; i < vectors.length; i += 4) {
            float x = vectors[i];
            float y = vectors[i + 1];
            float z = vectors[i + 2];
            float w = vectors[i + 3];
            vectors[i]     = m[0]  * x + m[1]  * y + m[2]  * z + m[3]  * w;
            vectors[i + 1] = m[4]  * x + m[5]  * y + m[6]  * z + m[7]  * w;
            vectors[i + 2] = m[8]  * x + m[9]  * y + m[10] * z + m[11] * w;
            vectors[i + 3] = m[12] * x + m[13] * y + m[14] * z + m[15] * w;
        }
    }

    public void transform(VertexArray in, float[] out, boolean W) {
        if (in == null || out == null) {
            throw new NullPointerException();
        }
        int comps = in.getComponentCount();
        int count = in.getVertexCount();
        if (comps == 4 || out.length < count * 4) {
            throw new IllegalArgumentException();
        }
        float wVal = W ? 1.0f : 0.0f;
        for (int i = 0; i < count; i++) {
            float x = in.getComponentAsFloat(i, 0);
            float y = comps > 1 ? in.getComponentAsFloat(i, 1) : 0.0f;
            float z = comps > 2 ? in.getComponentAsFloat(i, 2) : 0.0f;
            int o = i * 4;
            out[o]     = m[0]  * x + m[1]  * y + m[2]  * z + m[3]  * wVal;
            out[o + 1] = m[4]  * x + m[5]  * y + m[6]  * z + m[7]  * wVal;
            out[o + 2] = m[8]  * x + m[9]  * y + m[10] * z + m[11] * wVal;
            out[o + 3] = m[12] * x + m[13] * y + m[14] * z + m[15] * wVal;
        }
    }

    /** Writes this row-major matrix into `dst[offset..offset+16]` in column-major OpenGL order. */
    void writeColumnMajor(float[] dst, int offset) {
        for (int col = 0; col < 4; col++) {
            for (int row = 0; row < 4; row++) {
                dst[offset + col * 4 + row] = m[row * 4 + col];
            }
        }
    }
}
