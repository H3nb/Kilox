// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class FigureLayout {
    private AffineTrans transform;
    private AffineTrans[] transforms;
    private int scaleX, scaleY, parallelWidth, parallelHeight, centerX, centerY;
    private int projection, near, far, perspectiveWidth, perspectiveHeight;

    public FigureLayout() { this(null, 512, 512, 0, 0); }
    public FigureLayout(AffineTrans transform, int sx, int sy, int cx, int cy) {
        setAffineTrans(transform);
        setScale(sx, sy);
        setCenter(cx, cy);
    }
    FigureLayout(FigureLayout source) {
        transform = source.transform;
        transforms = source.transforms;
        scaleX = source.scaleX;
        scaleY = source.scaleY;
        parallelWidth = source.parallelWidth;
        parallelHeight = source.parallelHeight;
        centerX = source.centerX;
        centerY = source.centerY;
        projection = source.projection;
        near = source.near;
        far = source.far;
        perspectiveWidth = source.perspectiveWidth;
        perspectiveHeight = source.perspectiveHeight;
    }
    public final AffineTrans getAffineTrans() { return transform; }
    public final void setAffineTrans(AffineTrans transform) { this.transform = transform; }
    public final void setAffineTransArray(AffineTrans[] values) { setAffineTrans(values); }
    public final void setAffineTrans(AffineTrans[] values) {
        if (values == null) throw new NullPointerException();
        AffineTrans[] copy = new AffineTrans[values.length];
        for (int i = 0; i < values.length; i++) {
            if (values[i] == null) throw new NullPointerException();
            copy[i] = values[i];
        }
        transforms = copy;
    }
    public final void selectAffineTrans(int index) { transform = affineAt(index); }
    final AffineTrans affineAt(int index) {
        if (transforms == null || index < 0 || index >= transforms.length) throw new IllegalArgumentException();
        return transforms[index];
    }
    public final int getScaleX() { return scaleX; }
    public final int getScaleY() { return scaleY; }
    public final void setScale(int sx, int sy) {
        scaleX = sx;
        scaleY = sy;
        projection = 0;
    }
    public final int getParallelWidth() { return parallelWidth; }
    public final int getParallelHeight() { return parallelHeight; }
    public final void setParallelSize(int width, int height) {
        if (width < 0 || height < 0) throw new IllegalArgumentException();
        parallelWidth = width;
        parallelHeight = height;
        projection = 1;
    }
    public final int getCenterX() { return centerX; }
    public final int getCenterY() { return centerY; }
    public final void setCenter(int x, int y) { centerX = x; centerY = y; }
    public final void setPerspective(int zNear, int zFar, int angle) {
        checkDepth(zNear, zFar);
        if (angle <= 0 || angle >= 2048) throw new IllegalArgumentException();
        projection = 2;
        near = zNear;
        far = zFar;
        perspectiveWidth = angle;
    }
    public final void setPerspective(int zNear, int zFar, int width, int height) {
        checkDepth(zNear, zFar);
        if (width < 0 || height < 0) throw new IllegalArgumentException();
        projection = 3;
        near = zNear;
        far = zFar;
        perspectiveWidth = width;
        perspectiveHeight = height;
    }
    private static void checkDepth(int near, int far) {
        if (near < 1 || near >= 32767 || far < 2 || far >= 32768 || near >= far) {
            throw new IllegalArgumentException();
        }
    }

    final void write(int[] state, int x, int y) {
        if (transform == null) state[0] = state[5] = state[10] = 4096;
        else transform.get(state);
        state[12] = projection;
        state[13] = projection == 0 ? scaleX : projection == 1 ? parallelWidth : perspectiveWidth;
        state[14] = projection == 0 ? scaleY : projection == 1 ? parallelHeight : perspectiveHeight;
        state[15] = near;
        state[16] = far;
        state[17] = centerX;
        state[18] = centerY;
        state[19] = x;
        state[20] = y;
    }
}
