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
        float[] inv = new float[16];

        inv[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15]
            + a[9] * a[7] * a[14] + a[13] * a[6] * a[11] - a[13] * a[7] * a[10];
        inv[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15]
            - a[8] * a[7] * a[14] - a[12] * a[6] * a[11] + a[12] * a[7] * a[10];
        inv[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15]
            + a[8] * a[7] * a[13] + a[12] * a[5] * a[11] - a[12] * a[7] * a[9];
        inv[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14]
            - a[8] * a[6] * a[13] - a[12] * a[5] * a[10] + a[12] * a[6] * a[9];

        inv[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15]
            - a[9] * a[3] * a[14] - a[13] * a[2] * a[11] + a[13] * a[3] * a[10];
        inv[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15]
            + a[8] * a[3] * a[14] + a[12] * a[2] * a[11] - a[12] * a[3] * a[10];
        inv[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15]
            - a[8] * a[3] * a[13] - a[12] * a[1] * a[11] + a[12] * a[3] * a[9];
        inv[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14]
            + a[8] * a[2] * a[13] + a[12] * a[1] * a[10] - a[12] * a[2] * a[9];

        inv[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15]
            + a[5] * a[3] * a[14] + a[13] * a[2] * a[7] - a[13] * a[3] * a[6];
        inv[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15]
            - a[4] * a[3] * a[14] - a[12] * a[2] * a[7] + a[12] * a[3] * a[6];
        inv[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15]
            + a[4] * a[3] * a[13] + a[12] * a[1] * a[7] - a[12] * a[3] * a[5];
        inv[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14]
            - a[4] * a[2] * a[13] - a[12] * a[1] * a[6] + a[12] * a[2] * a[5];

        inv[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11]
            - a[5] * a[3] * a[10] - a[9] * a[2] * a[7] + a[9] * a[3] * a[6];
        inv[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11]
            + a[4] * a[3] * a[10] + a[8] * a[2] * a[7] - a[8] * a[3] * a[6];
        inv[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11]
            - a[4] * a[3] * a[9] - a[8] * a[1] * a[7] + a[8] * a[3] * a[5];
        inv[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10]
            + a[4] * a[2] * a[9] + a[8] * a[1] * a[6] - a[8] * a[2] * a[5];

        float det = a[0] * inv[0] + a[1] * inv[4] + a[2] * inv[8] + a[3] * inv[12];
        if (det == 0.0f) {
            throw new ArithmeticException();
        }
        float invDet = 1.0f / det;
        for (int i = 0; i < 16; i++) {
            a[i] = inv[i] * invDet;
        }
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
        float[] res = new float[16];
        for (int r = 0; r < 4; r++) {
            int rowOff = r * 4;
            float a0 = m[rowOff];
            float a1 = m[rowOff + 1];
            float a2 = m[rowOff + 2];
            float a3 = m[rowOff + 3];
            for (int c = 0; c < 4; c++) {
                res[rowOff + c] = a0 * rhs[c] + a1 * rhs[4 + c] + a2 * rhs[8 + c] + a3 * rhs[12 + c];
            }
        }
        System.arraycopy(res, 0, m, 0, 16);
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

        float[] rot = new float[] {
            t * x * x + c,     t * x * y - s * z, t * x * z + s * y, 0.0f,
            t * x * y + s * z, t * y * y + c,     t * y * z - s * x, 0.0f,
            t * x * z - s * y, t * y * z + s * x, t * z * z + c,     0.0f,
            0.0f,              0.0f,              0.0f,              1.0f
        };
        postMultiplyRaw(rot);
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

        float[] rot = new float[] {
            1.0f - 2.0f * (yy + zz), 2.0f * (xy - wz),        2.0f * (xz + wy),        0.0f,
            2.0f * (xy + wz),        1.0f - 2.0f * (xx + zz), 2.0f * (yz - wx),        0.0f,
            2.0f * (xz - wy),        2.0f * (yz + wx),        1.0f - 2.0f * (xx + yy), 0.0f,
            0.0f,                    0.0f,                    0.0f,                    1.0f
        };
        postMultiplyRaw(rot);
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
