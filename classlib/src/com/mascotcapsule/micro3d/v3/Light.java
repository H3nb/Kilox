// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class Light {
    private Vector3D direction;
    private int intensity, ambient;

    public Light() { this(new Vector3D(0, 0, 4096), 4096, 0); }
    public Light(Vector3D direction, int intensity, int ambient) {
        setParallelLightDirection(direction);
        setParallelLightIntensity(intensity);
        setAmbientIntensity(ambient);
    }
    public final int getDirIntensity() { return getParallelLightIntensity(); }
    public final int getParallelLightIntensity() { return intensity; }
    public final void setDirIntensity(int value) { setParallelLightIntensity(value); }
    public final void setParallelLightIntensity(int value) { intensity = value; }
    public final int getAmbIntensity() { return getAmbientIntensity(); }
    public final int getAmbientIntensity() { return ambient; }
    public final void setAmbIntensity(int value) { setAmbientIntensity(value); }
    public final void setAmbientIntensity(int value) { ambient = value; }
    public final Vector3D getDirection() { return getParallelLightDirection(); }
    public final Vector3D getParallelLightDirection() { return new Vector3D(direction); }
    public final void setDirection(Vector3D value) { setParallelLightDirection(value); }
    public final void setParallelLightDirection(Vector3D value) {
        if (value == null) throw new NullPointerException();
        direction = new Vector3D(value);
    }
}
