// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class AffineTrans {
    public int m00, m01, m02, m03;
    public int m10, m11, m12, m13;
    public int m20, m21, m22, m23;

    public AffineTrans() {}
    public AffineTrans(AffineTrans copy) { set(copy); }
    public AffineTrans(int[] matrix) { set(matrix); }
    public AffineTrans(int[] matrix, int offset) { set(matrix, offset); }
    public AffineTrans(int[][] rows) { set(rows); }
    public AffineTrans(int a, int b, int c, int d, int e, int f, int g, int h, int i, int j, int k, int l) {
        set(a, b, c, d, e, f, g, h, i, j, k, l);
    }

    public final void setIdentity() { set(4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0); }
    public final void set(int a, int b, int c, int d, int e, int f, int g, int h, int i, int j, int k, int l) {
        m00 = a; m01 = b; m02 = c; m03 = d;
        m10 = e; m11 = f; m12 = g; m13 = h;
        m20 = i; m21 = j; m22 = k; m23 = l;
    }
    public final void set(AffineTrans a) {
        set(a.m00, a.m01, a.m02, a.m03, a.m10, a.m11, a.m12, a.m13, a.m20, a.m21, a.m22, a.m23);
    }
    public final void set(int[][] a) {
        if (a.length < 3 || a[0].length < 4 || a[1].length < 4 || a[2].length < 4) {
            throw new IllegalArgumentException();
        }
        set(a[0][0], a[0][1], a[0][2], a[0][3], a[1][0], a[1][1], a[1][2], a[1][3],
                a[2][0], a[2][1], a[2][2], a[2][3]);
    }
    public final void set(int[] a) { set(a, 0); }
    public final void set(int[] a, int i) {
        if (i < 0 || i > a.length - 12) throw new IllegalArgumentException();
        set(a[i], a[i+1], a[i+2], a[i+3], a[i+4], a[i+5], a[i+6], a[i+7],
                a[i+8], a[i+9], a[i+10], a[i+11]);
    }
    public final void get(int[] a) { get(a, 0); }
    public final void get(int[] a, int i) {
        if (i < 0 || i > a.length - 12) throw new IllegalArgumentException();
        a[i] = m00; a[i+1] = m01; a[i+2] = m02; a[i+3] = m03;
        a[i+4] = m10; a[i+5] = m11; a[i+6] = m12; a[i+7] = m13;
        a[i+8] = m20; a[i+9] = m21; a[i+10] = m22; a[i+11] = m23;
    }

    private static int dot(int a, int b, int c, int x, int y, int z) {
        return Vector3D.dot(a, b, c, x, y, z);
    }

    public final Vector3D transPoint(Vector3D v) { return transform(v); }
    public final Vector3D transform(Vector3D v) {
        return new Vector3D(dot(m00, m01, m02, v.x, v.y, v.z) + m03,
                dot(m10, m11, m12, v.x, v.y, v.z) + m13, dot(m20, m21, m22, v.x, v.y, v.z) + m23);
    }

    public final void multiply(AffineTrans a) { mul(a); }
    public final void mul(AffineTrans a) { mul(this, a); }
    public final void multiply(AffineTrans a, AffineTrans b) { mul(a, b); }
    public final void mul(AffineTrans a, AffineTrans b) {
        set(dot(a.m00, a.m01, a.m02, b.m00, b.m10, b.m20),
                dot(a.m00, a.m01, a.m02, b.m01, b.m11, b.m21),
                dot(a.m00, a.m01, a.m02, b.m02, b.m12, b.m22),
                dot(a.m00, a.m01, a.m02, b.m03, b.m13, b.m23) + a.m03,
                dot(a.m10, a.m11, a.m12, b.m00, b.m10, b.m20),
                dot(a.m10, a.m11, a.m12, b.m01, b.m11, b.m21),
                dot(a.m10, a.m11, a.m12, b.m02, b.m12, b.m22),
                dot(a.m10, a.m11, a.m12, b.m03, b.m13, b.m23) + a.m13,
                dot(a.m20, a.m21, a.m22, b.m00, b.m10, b.m20),
                dot(a.m20, a.m21, a.m22, b.m01, b.m11, b.m21),
                dot(a.m20, a.m21, a.m22, b.m02, b.m12, b.m22),
                dot(a.m20, a.m21, a.m22, b.m03, b.m13, b.m23) + a.m23);
    }

    public final void rotationX(int angle) { setRotationX(angle); }
    public final void rotationY(int angle) { setRotationY(angle); }
    public final void rotationZ(int angle) { setRotationZ(angle); }
    public final void setRotationX(int angle) {
        double r = Util3D.radians(angle);
        int c = Util3D.fixed(Math.cos(r)), s = Util3D.fixed(Math.sin(r));
        m00 = 4096; m01 = 0; m02 = 0;
        m10 = 0; m11 = c; m12 = -s;
        m20 = 0; m21 = s; m22 = c;
    }
    public final void setRotationY(int angle) {
        double r = Util3D.radians(angle);
        int c = Util3D.fixed(Math.cos(r)), s = Util3D.fixed(Math.sin(r));
        m00 = c; m01 = 0; m02 = s;
        m10 = 0; m11 = 4096; m12 = 0;
        m20 = -s; m21 = 0; m22 = c;
    }
    public final void setRotationZ(int angle) {
        double r = Util3D.radians(angle);
        int c = Util3D.fixed(Math.cos(r)), s = Util3D.fixed(Math.sin(r));
        m00 = c; m01 = -s; m02 = 0;
        m10 = s; m11 = c; m12 = 0;
        m20 = 0; m21 = 0; m22 = 4096;
    }
    public final void rotationV(Vector3D axis, int angle) { setRotation(axis, angle); }
    public final void setRotation(Vector3D axis, int angle) {
        if (axis == null) throw new NullPointerException();
        double length = Vector3D.length(axis.x, axis.y, axis.z);
        if (length == 0) {
            m00 = 4096; m01 = 0; m02 = 0;
            m10 = 0; m11 = 4096; m12 = 0;
            m20 = 0; m21 = 0; m22 = 4096;
            return;
        }
        double x = axis.x / length, y = axis.y / length, z = axis.z / length;
        double r = Util3D.radians(angle), c = Math.cos(r), s = Math.sin(r), k = 1 - c;
        m00 = Util3D.fixed(c+x*x*k); m01 = Util3D.fixed(x*y*k-z*s); m02 = Util3D.fixed(x*z*k+y*s);
        m10 = Util3D.fixed(y*x*k+z*s); m11 = Util3D.fixed(c+y*y*k); m12 = Util3D.fixed(y*z*k-x*s);
        m20 = Util3D.fixed(z*x*k-y*s); m21 = Util3D.fixed(z*y*k+x*s); m22 = Util3D.fixed(c+z*z*k);
    }

    public final void setViewTrans(Vector3D pos, Vector3D look, Vector3D up) { lookAt(pos, look, up); }
    public final void lookAt(Vector3D pos, Vector3D look, Vector3D up) {
        if (pos == null || look == null || up == null) throw new NullPointerException();
        Vector3D forward = new Vector3D(look);
        forward.unit();
        Vector3D upUnit = new Vector3D(up);
        upUnit.unit();
        Vector3D right = Vector3D.outerProduct(forward, upUnit);
        right.unit();
        Vector3D down = Vector3D.outerProduct(forward, right);
        down.unit();
        set(right.x, right.y, right.z, -right.innerProduct(pos),
                down.x, down.y, down.z, -down.innerProduct(pos),
                forward.x, forward.y, forward.z, -forward.innerProduct(pos));
    }
}
