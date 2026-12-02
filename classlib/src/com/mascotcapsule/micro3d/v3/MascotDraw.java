// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import static com.mascotcapsule.micro3d.v3.Graphics3D.*;

final class MascotDraw {
    final int[] state = new int[39];
    final int[] model;
    final int[] postureTable;
    final int postureAction;
    final int postureFrame;
    final int[] vertices, normals, coordinates, colors;
    final byte[] texture, sphere;
    MascotDraw next;

    MascotDraw(Texture image, int x, int y, FigureLayout layout, Effect3D effect, int command, int count,
            int[] vertices, int[] normals, int[] coordinates, int[] colors) {
        this(image, x, y, layout, effect, command, count, vertices, normals, coordinates, colors, -1);
    }

    MascotDraw(Texture image, int x, int y, FigureLayout layout, Effect3D effect, int command, int count,
            int[] vertices, int[] normals, int[] coordinates, int[] colors, int packedOffset) {
        int points = verticesPerPrimitive(command);
        if (points == 0 || count < 1 || count > 255) throw new IllegalArgumentException();
        if (points >= 3 && (command & 0x300) == 0x100) {
            throw new IllegalArgumentException("Invalid primitive normal format");
        }
        model = null;
        postureTable = null;
        postureAction = 0;
        postureFrame = 0;
        int size = count * points;
        int normalSize = normalCount(command, count, size);
        int coordinateSize = coordinateCount(command, count, size);
        int colorSize = colorCount(command, count);
        boolean usesTexture = coordinateSize != 0 && image != null;
        if (usesTexture && (image.bitmap == null || !image.forModel)) {
            throw new IllegalArgumentException("Invalid model texture");
        }
        if (packedOffset >= 0) {
            this.vertices = copy(vertices, packedOffset, size * 3);
            int offset = packedOffset + size * 3;
            this.normals = copy(vertices, offset, normalSize);
            offset += normalSize;
            this.coordinates = copy(vertices, offset, coordinateSize);
            this.colors = copy(vertices, offset + coordinateSize, colorSize);
        } else {
            this.vertices = copy(vertices, 0, size * 3);
            this.normals = copy(normals, 0, normalSize);
            this.coordinates = copy(coordinates, 0, coordinateSize);
            this.colors = copy(colors, 0, colorSize);
        }
        texture = usesTexture ? image.bitmap : null;
        Texture env = effect.getSphereTexture();
        sphere = env == null ? null : env.bitmap;
        layout.write(state, x, y);
        effect.write(state);
        state[32] = command;
        state[33] = count;
    }

    MascotDraw(Figure figure, int x, int y, FigureLayout layout, Effect3D effect) {
        model = figure.model;
        if (model == null) throw new IllegalArgumentException("Disposed figure");
        postureTable = figure.postureTable;
        postureAction = figure.postureAction;
        postureFrame = figure.postureFrame;
        vertices = normals = coordinates = colors = null;
        Texture image = figure.getTexture();
        if (image != null && image.bitmap == null) throw new IllegalArgumentException("Disposed model texture");
        texture = image == null ? null : image.bitmap;
        Texture env = effect.getSphereTexture();
        sphere = env == null ? null : env.bitmap;
        layout.write(state, x, y);
        effect.write(state);
        state[32] = (effect.getLight() == null ? 0 : PATTR_LIGHTING) | (sphere == null ? 0 : PATTR_SPHERE_MAP);
        state[33] = figure.patternMask;
    }

    static int verticesPerPrimitive(int command) {
        switch (command & 0xff000000) {
            case PRIMITVE_TRIANGLES: return 3;
            case PRIMITVE_QUADS: return 4;
            case PRIMITVE_LINES: return 2;
            case PRIMITVE_POINTS: case PRIMITVE_POINT_SPRITES: return 1;
            default: return 0;
        }
    }

    static int normalCount(int command, int count, int vertices) {
        if (verticesPerPrimitive(command) < 3) return 0;
        switch (command & 0x300) {
            case PDATA_NORMAL_PER_FACE: return count * 3;
            case PDATA_NORMAL_PER_VERTEX: return vertices * 3;
            default: return 0;
        }
    }

    static int coordinateCount(int command, int count, int vertices) {
        int format = command & 0x3000;
        if ((command & 0xff000000) == PRIMITVE_POINT_SPRITES) {
            return 8 * (format == PDATA_POINT_SPRITE_PARAMS_PER_CMD ? 1 : count);
        }
        return verticesPerPrimitive(command) >= 3 && format == PDATA_TEXURE_COORD ? vertices * 2 : 0;
    }

    static int colorCount(int command, int count) {
        switch (command & 0xff000000) {
            case PRIMITVE_POINT_SPRITES: return 0;
            case PRIMITVE_POINTS: case PRIMITVE_LINES:
                return (command & 0xc00) == PDATA_COLOR_PER_COMMAND ? 1 : count;
            default:
                switch (command & 0xc00) {
                    case PDATA_COLOR_PER_COMMAND: return 1;
                    case PDATA_COLOR_PER_FACE: return count;
                    default: return 0;
                }
        }
    }

    private static int[] copy(int[] source, int offset, int count) {
        if (count == 0) return null;
        if (source == null) throw new NullPointerException();
        if (offset < 0 || offset > source.length - count) throw new IllegalArgumentException("Short primitive data");
        int[] data = new int[count];
        System.arraycopy(source, offset, data, 0, count);
        return data;
    }
}
