// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.io.IOException;

public class Figure {
    int[] model;
    private Texture[] textures;
    private int textureIndex;

    public Figure(byte[] data) {
        if (data == null) throw new NullPointerException();
        model = load(data);
        if (model == null) throw new IllegalArgumentException("Unsupported or invalid MBAC model");
    }

    public Figure(String name) throws IOException { this(MascotResource.read(name)); }

    public final void dispose() {
        model = null;
        textures = null;
        textureIndex = 0;
    }

    public final Texture getTexture() {
        return getNumTextures() == 0 ? null : textures[textureIndex];
    }

    public final Texture[] getTextures() {
        if (textures == null) return null;
        Texture[] result = new Texture[textures.length];
        System.arraycopy(textures, 0, result, 0, textures.length);
        return result;
    }

    public final int getNumTextures() { return textures == null ? 0 : textures.length; }

    public final void setTexture(Texture texture) {
        if (texture == null) {
            textures = null;
        } else {
            if (!texture.forModel) throw new IllegalArgumentException();
            if (textures == null || textures.length != 1 || textures[0] != texture) {
                textures = new Texture[] {texture};
            }
        }
        textureIndex = 0;
    }
    public final void setTexture(Texture[] values) { setTextures(values); }
    public final void setTextures(Texture[] values) {
        Texture[] replacement = new Texture[values.length];
        for (int i = 0; i < values.length; i++) {
            Texture texture = values[i];
            if (!texture.forModel) throw new IllegalArgumentException();
            replacement[i] = texture;
        }
        textures = replacement;
        textureIndex = 0;
    }

    public final void selectTexture(int index) {
        if (index < 0 || index >= getNumTextures()) throw new IllegalArgumentException();
        textureIndex = index;
    }

    public final int getNumPattern() { return model == null ? 0 : 1; }
    public final void setPattern(int mask) {
        if (model == null || (mask & ~1) != 0) throw new IllegalArgumentException();
    }

    private static native int[] load(byte[] data);
}
