// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.io.IOException;

public class Texture {
    final boolean forModel;
    byte[] bitmap;

    public Texture(byte[] data, boolean forModel) {
        this.forModel = forModel;
        bitmap = new byte[data.length];
        System.arraycopy(data, 0, bitmap, 0, data.length);
        validate();
    }

    public Texture(String name, boolean forModel) throws IOException {
        this.forModel = forModel;
        bitmap = MascotResource.read(name);
        validate();
    }

    private void validate() {
        if (!validBitmap(bitmap)) throw new IllegalArgumentException("Invalid Micro3D bitmap");
    }

    public final void dispose() { bitmap = null; }

    private static native boolean validBitmap(byte[] bitmap);
}
