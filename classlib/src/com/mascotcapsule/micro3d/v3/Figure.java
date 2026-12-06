// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.io.IOException;

public class Figure {
    int[] model;
    int[] postureTable;
    int postureAction;
    int postureFrame;
    private Texture[] textures;
    private int textureIndex;
    int patternMask;
    boolean patternExplicit;

    public Figure(byte[] data) {
        if (data == null) throw new NullPointerException();
        model = load(data);
        if (model == null) throw new IllegalArgumentException("Unsupported or invalid MBAC model");
    }

    public Figure(String name) throws IOException { this(MascotResource.read(name)); }

    public final void dispose() {
        model = null;
        postureTable = null;
        postureAction = 0;
        postureFrame = 0;
        textures = null;
        textureIndex = 0;
        patternMask = 0;
        patternExplicit = false;
    }

    public final void setPosture(ActionTable act, int action, int frame) {
        if (act == null) throw new NullPointerException();
        if (model == null || act.table == null) throw new IllegalStateException();
        if (action < 0 || action >= act.getNumActions()) throw new IllegalArgumentException();
        postureTable = act.table;
        postureAction = action;
        postureFrame = frame;
        patternExplicit = false;
    }

    final Object texturePayload() {
        if (textures == null || textures.length == 0) {
            return null;
        }
        if (textures.length == 1) {
            byte[] bmp = textures[0].bitmap;
            if (bmp == null) throw new IllegalArgumentException("Disposed model texture");
            return bmp;
        }
        byte[][] all = new byte[textures.length][];
        for (int i = 0; i < textures.length; i++) {
            byte[] bmp = textures[i].bitmap;
            if (bmp == null) throw new IllegalArgumentException("Disposed model texture");
            all[i] = bmp;
        }
        if (textureIndex > 0 && textureIndex < all.length) {
            all[0] = all[textureIndex];
        }
        return all;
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
        if (texture == null) throw new NullPointerException();
        if (!texture.forModel) throw new IllegalArgumentException();
        if (textures == null || textures.length != 1 || textures[0] != texture) {
            textures = new Texture[] {texture};
        }
        textureIndex = 0;
    }
    public final void setTexture(Texture[] values) { setTextures(values); }
    public final void setTextures(Texture[] values) {
        if (values == null) throw new NullPointerException();
        Texture[] replacement = new Texture[values.length];
        for (int i = 0; i < values.length; i++) {
            Texture texture = values[i];
            if (texture == null) throw new NullPointerException();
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

    public final int getNumPattern() { return model == null ? 0 : model[5]; }
    public final void setPattern(int mask) {
        int patterns = getNumPattern();
        if (model == null || patterns <= 0) throw new IllegalArgumentException();
        if (patterns < 32) {
            int allowed = patterns == 31 ? 0x7fffffff : ((1 << patterns) - 1);
            if ((mask & ~allowed) != 0) throw new IllegalArgumentException();
        }
        patternMask = mask;
        patternExplicit = true;
    }

    private static native int[] load(byte[] data);
}
