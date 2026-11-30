// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 RayIntersection picking result. */
public class RayIntersection {
    Node intersected;
    float distance;
    int submeshIndex;
    final float[] texS = new float[2];
    final float[] texT = new float[2];
    float normalX;
    float normalY;
    float normalZ = 1.0f;
    final float[] ray = new float[] { 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f };

    public RayIntersection() {}

    public Node getIntersected() {
        return intersected;
    }

    public float getDistance() {
        return distance;
    }

    public int getSubmeshIndex() {
        return submeshIndex;
    }

    public float getTextureS(int index) {
        if (index < 0 || index >= texS.length) {
            throw new IndexOutOfBoundsException();
        }
        return texS[index];
    }

    public float getTextureT(int index) {
        if (index < 0 || index >= texT.length) {
            throw new IndexOutOfBoundsException();
        }
        return texT[index];
    }

    public float getNormalX() {
        return normalX;
    }

    public float getNormalY() {
        return normalY;
    }

    public float getNormalZ() {
        return normalZ;
    }

    public void getRay(float[] ray) {
        if (ray == null) {
            throw new NullPointerException();
        }
        if (ray.length < 6) {
            throw new IllegalArgumentException();
        }
        System.arraycopy(this.ray, 0, ray, 0, 6);
    }
}
