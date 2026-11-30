// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import java.nio.Buffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.util.Hashtable;

abstract class GlesTextures extends GlesState {
    private final GlesTexture defaultTexture = new GlesTexture();
    private final GlesTextureUnit[] units = {
        new GlesTextureUnit(defaultTexture), new GlesTextureUnit(defaultTexture)
    };
    private final Object[][] textureTransfer = new Object[units.length][];
    private final Hashtable textures = new Hashtable();
    private int nextTexture = 1;
    private int clientTexture;

    private int unit(int name) {
        int index = name - GL_TEXTURE0;
        if (index >= 0 && index < units.length) return index;
        fail(GL_INVALID_ENUM);
        return -1;
    }

    public final void glActiveTexture(int name) {
        int index = unit(name);
        if (index >= 0) selectTexture(index);
    }

    public final void glClientActiveTexture(int name) {
        int index = unit(name);
        if (index >= 0) clientTexture = index;
    }

    final int clientTexture() { return clientTexture; }
    final int textureBinding() { return units[activeTexture].name; }
    final void enableTexture(boolean enabled) { units[activeTexture].enabled = enabled; }
    final GlesArray textureCoordinates() { return units[clientTexture].coordinates; }

    public final void glMultiTexCoord4f(int name, float s, float t, float r, float q) {
        int index = unit(name);
        if (index < 0) return;
        float[] coords = units[index].current;
        coords[0] = s;
        coords[1] = t;
        coords[2] = r;
        coords[3] = q;
    }

    public final void glMultiTexCoord4x(int name, int s, int t, int r, int q) {
        glMultiTexCoord4f(name, fixed(s), fixed(t), fixed(r), fixed(q));
    }

    private boolean target(int target) {
        if (target == GL_TEXTURE_2D) return true;
        fail(GL_INVALID_ENUM);
        return false;
    }

    public final void glBindTexture(int target, int name) {
        if (!target(target)) return;
        GlesTexture texture = defaultTexture;
        if (name != 0) {
            Integer key = new Integer(name);
            Object existing = textures.get(key);
            if (existing instanceof GlesTexture) texture = (GlesTexture) existing;
            else {
                texture = new GlesTexture();
                textures.put(key, texture);
            }
        }
        bind(units[activeTexture], name, texture);
    }

    private static void bind(GlesTextureUnit unit, int name, GlesTexture texture) {
        unit.name = name;
        unit.texture = texture;
        unit.transfer[1] = null;
    }

    public final boolean glIsTexture(int name) {
        return textures.get(new Integer(name)) instanceof GlesTexture;
    }

    private int generate() {
        Integer key;
        do { key = new Integer(nextTexture++); } while (key.intValue() == 0 || textures.get(key) != null);
        textures.put(key, key);
        return key.intValue();
    }

    private void delete(int name) {
        if (name == 0) return;
        textures.remove(new Integer(name));
        for (int i = 0; i < units.length; i++) {
            if (units[i].name == name) bind(units[i], 0, defaultTexture);
        }
    }

    public final void glGenTextures(int count, int[] values, int offset) {
        if (!names(count, values, offset)) return;
        for (int i = 0; i < count; i++) values[offset + i] = generate();
    }

    public final void glDeleteTextures(int count, int[] values, int offset) {
        if (!names(count, values, offset)) return;
        for (int i = 0; i < count; i++) delete(values[offset + i]);
    }

    public final void glGenTextures(int count, IntBuffer values) {
        if (!names(count, values)) return;
        for (int i = 0; i < count; i++) values.put(values.position() + i, generate());
    }

    public final void glDeleteTextures(int count, IntBuffer values) {
        if (!names(count, values)) return;
        for (int i = 0; i < count; i++) delete(values.get(values.position() + i));
    }

    private boolean names(int count, int[] values, int offset) {
        if (count < 0) { fail(GL_INVALID_VALUE); return false; }
        if (values == null || offset < 0 || offset > values.length) throw new IllegalArgumentException();
        require(values.length - offset, count);
        return true;
    }

    private boolean names(int count, IntBuffer values) {
        if (count < 0) { fail(GL_INVALID_VALUE); return false; }
        if (values == null) throw new IllegalArgumentException();
        require(values.remaining(), count);
        return true;
    }

    private boolean image(int target, int level, int format, int type) {
        if (!target(target)) return false;
        if (GlesPixels.components(format) == 0 || type != GL_UNSIGNED_BYTE && !GlesPixels.packed(type)) {
            fail(GL_INVALID_ENUM);
            return false;
        }
        if (type == GL_UNSIGNED_SHORT_5_6_5 && format != GL_RGB
                || (type == GL_UNSIGNED_SHORT_4_4_4_4 || type == GL_UNSIGNED_SHORT_5_5_5_1) && format != GL_RGBA) {
            fail(GL_INVALID_OPERATION);
            return false;
        }
        if (level < 0 || level >= GlesTexture.LEVELS) { fail(GL_INVALID_VALUE); return false; }
        return true;
    }

    private static boolean imageSize(int size, int limit) {
        return size >= 0 && size <= limit && (size & (size - 1)) == 0;
    }

    public final void glTexImage2D(int target, int level, int internalFormat, int width, int height,
            int border, int format, int type, Buffer pixels) {
        if (!image(target, level, format, type)) return;
        if (GlesPixels.components(internalFormat) == 0) { fail(GL_INVALID_ENUM); return; }
        if (internalFormat != format) { fail(GL_INVALID_OPERATION); return; }
        int limit = GlesTexture.MAX_SIZE >> level;
        if (border != 0 || !imageSize(width, limit) || !imageSize(height, limit)) {
            fail(GL_INVALID_VALUE);
            return;
        }
        int components = GlesPixels.components(format);
        GlesPixels.validate(pixels, width, height, components, type, unpackAlignment);
        byte[] data = new byte[width * height * components];
        GlesPixels.copy(pixels, data, 0, width * components, width, height, components, type, unpackAlignment);
        GlesTexture texture = units[activeTexture].texture;
        texture.define(level, width, height, format, data);
        texture.changed(level);
    }

    public final void glTexSubImage2D(int target, int level, int x, int y, int width, int height,
            int format, int type, Buffer pixels) {
        if (!image(target, level, format, type)) return;
        if (pixels == null) throw new IllegalArgumentException();
        GlesTexture texture = units[activeTexture].texture;
        byte[] data = texture.pixels[level];
        if (data == null || texture.formats[level] != format) { fail(GL_INVALID_OPERATION); return; }
        int imageWidth = texture.widths[level], imageHeight = texture.heights[level];
        if (x < 0 || y < 0 || width < 0 || height < 0 || width > imageWidth - x || height > imageHeight - y) {
            fail(GL_INVALID_VALUE);
            return;
        }
        if (width == 0 || height == 0) return;
        int components = GlesPixels.components(format);
        GlesPixels.validate(pixels, width, height, components, type, unpackAlignment);
        GlesPixels.copy(pixels, data, (y * imageWidth + x) * components, imageWidth * components,
                width, height, components, type, unpackAlignment);
        texture.changed(level);
    }

    public final void glTexParameterf(int target, int name, float value) {
        if (value != (int) value) { fail(GL_INVALID_ENUM); return; }
        glTexParameteri(target, name, (int) value);
    }

    public final void glTexParameterx(int target, int name, int value) { glTexParameteri(target, name, value); }

    public final void glTexParameteri(int target, int name, int value) {
        if (!target(target)) return;
        GlesTexture texture = units[activeTexture].texture;
        switch (name) {
            case GL_TEXTURE_MIN_FILTER:
                if (value == GL_NEAREST || value == GL_LINEAR || value >= GL_NEAREST_MIPMAP_NEAREST
                        && value <= GL_LINEAR_MIPMAP_LINEAR) { texture.min = value; return; }
                break;
            case GL_TEXTURE_MAG_FILTER:
                if (value == GL_NEAREST || value == GL_LINEAR) { texture.mag = value; return; }
                break;
            case GL_TEXTURE_WRAP_S: case GL_TEXTURE_WRAP_T:
                if (value == GL_REPEAT || value == GL_CLAMP_TO_EDGE) {
                    if (name == GL_TEXTURE_WRAP_S) texture.wrapS = value;
                    else texture.wrapT = value;
                    return;
                }
                break;
            case GL_GENERATE_MIPMAP:
                texture.generateMipmaps = value != GL_FALSE;
                return;
            default: break;
        }
        fail(GL_INVALID_ENUM);
    }

    public final void glTexEnvf(int target, int name, float value) {
        if (value != (int) value) { fail(GL_INVALID_ENUM); return; }
        glTexEnvi(target, name, (int) value);
    }

    public final void glTexEnvx(int target, int name, int value) { glTexEnvi(target, name, value); }

    public final void glTexEnvi(int target, int name, int value) {
        if (target != GL_TEXTURE_ENV || name != GL_TEXTURE_ENV_MODE || value != GL_MODULATE
                && value != GL_REPLACE && value != GL_DECAL && value != GL_BLEND && value != GL_ADD) {
            fail(GL_INVALID_ENUM);
            return;
        }
        units[activeTexture].envMode = value;
    }

    private int envComponents(int name) { return name == GL_TEXTURE_ENV_COLOR ? 4 : 1; }

    private boolean envColor(int target, int name) {
        if (target == GL_TEXTURE_ENV && name == GL_TEXTURE_ENV_COLOR) return true;
        fail(GL_INVALID_ENUM);
        return false;
    }

    public final void glTexEnvfv(int target, int name, float[] values, int offset) {
        range(values, offset, envComponents(name));
        if (name == GL_TEXTURE_ENV_MODE) glTexEnvf(target, name, values[offset]);
        else if (envColor(target, name)) {
            for (int i = 0; i < 4; i++) units[activeTexture].envColor[i] = clamp(values[offset + i]);
        }
    }

    public final void glTexEnvfv(int target, int name, FloatBuffer values) {
        if (values == null) throw new IllegalArgumentException();
        require(values.remaining(), envComponents(name));
        int start = values.position();
        if (name == GL_TEXTURE_ENV_MODE) glTexEnvf(target, name, values.get(start));
        else if (envColor(target, name)) {
            for (int i = 0; i < 4; i++) units[activeTexture].envColor[i] = clamp(values.get(start + i));
        }
    }

    public final void glTexEnvxv(int target, int name, int[] values, int offset) {
        if (values == null || offset < 0 || offset > values.length) throw new IllegalArgumentException();
        require(values.length - offset, envComponents(name));
        if (name == GL_TEXTURE_ENV_MODE) glTexEnvi(target, name, values[offset]);
        else if (envColor(target, name)) {
            for (int i = 0; i < 4; i++) units[activeTexture].envColor[i] = clamp(fixed(values[offset + i]));
        }
    }

    public final void glTexEnvxv(int target, int name, IntBuffer values) {
        if (values == null) throw new IllegalArgumentException();
        require(values.remaining(), envComponents(name));
        int start = values.position();
        if (name == GL_TEXTURE_ENV_MODE) glTexEnvi(target, name, values.get(start));
        else if (envColor(target, name)) {
            for (int i = 0; i < 4; i++) units[activeTexture].envColor[i] = clamp(fixed(values.get(start + i)));
        }
    }

    final boolean textureArraysContain(int last) {
        for (int i = 0; i < units.length; i++) {
            GlesTextureUnit unit = units[i];
            if (unit.enabled && unit.texture.complete() && unit.coordinates.enabled
                    && !unit.coordinates.contains(last)) return false;
        }
        return true;
    }

    final Object[][] prepareTextures(int first, int count) {
        boolean textured = false;
        for (int i = 0; i < units.length; i++) {
            GlesTextureUnit unit = units[i];
            if (unit.enabled && unit.texture.complete()) {
                textureTransfer[i] = unit.prepare(textureMatrices[i], first, count);
                textured = true;
            } else {
                textureTransfer[i] = null;
            }
        }
        return textured ? textureTransfer : null;
    }
}
