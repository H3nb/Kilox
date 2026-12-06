// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.util.Vector;
import javax.microedition.lcdui.Graphics;

public class Graphics3D {
    public static final int COMMAND_LIST_VERSION_1_0 = 0xfe000001, COMMAND_END = 0x80000000,
            COMMAND_NOP = 0x81000000, COMMAND_FLUSH = 0x82000000, COMMAND_ATTRIBUTE = 0x83000000,
            COMMAND_CLIP = 0x84000000, COMMAND_CENTER = 0x85000000, COMMAND_TEXTURE_INDEX = 0x86000000,
            COMMAND_AFFINE_INDEX = 0x87000000, COMMAND_PARALLEL_SCALE = 0x90000000,
            COMMAND_PARALLEL_SIZE = 0x91000000, COMMAND_PERSPECTIVE_FOV = 0x92000000,
            COMMAND_PERSPECTIVE_WH = 0x93000000, COMMAND_AMBIENT_LIGHT = 0xa0000000,
            COMMAND_DIRECTION_LIGHT = 0xa1000000, COMMAND_THRESHOLD = 0xaf000000;
    public static final int PRIMITVE_POINTS = 0x01000000, PRIMITVE_LINES = 0x02000000,
            PRIMITVE_TRIANGLES = 0x03000000, PRIMITVE_QUADS = 0x04000000,
            PRIMITVE_POINT_SPRITES = 0x05000000;
    public static final int POINT_SPRITE_LOCAL_SIZE = 0, POINT_SPRITE_PIXEL_SIZE = 1,
            POINT_SPRITE_PERSPECTIVE = 0, POINT_SPRITE_NO_PERS = 2;
    public static final int ENV_ATTR_LIGHTING = 1, ENV_ATTR_SPHERE_MAP = 2,
            ENV_ATTR_TOON_SHADING = 4, ENV_ATTR_SEMI_TRANSPARENT = 8;
    public static final int PATTR_LIGHTING = 1, PATTR_SPHERE_MAP = 2, PATTR_COLORKEY = 16,
            PATTR_BLEND_NORMAL = 0, PATTR_BLEND_HALF = 32, PATTR_BLEND_ADD = 64, PATTR_BLEND_SUB = 96;
    public static final int PDATA_NORMAL_NONE = 0, PDATA_NORMAL_PER_FACE = 512, PDATA_NORMAL_PER_VERTEX = 768,
            PDATA_COLOR_NONE = 0, PDATA_COLOR_PER_COMMAND = 1024, PDATA_COLOR_PER_FACE = 2048;
    public static final int PDATA_TEXURE_COORD_NONE = 0, PDATA_TEXURE_COORD = 12288,
            PDATA_POINT_SPRITE_PARAMS_PER_CMD = 4096, PDATA_POINT_SPRITE_PARAMS_PER_FACE = 8192,
            PDATA_POINT_SPRITE_PARAMS_PER_VERTEX = 12288;

    private Graphics target;
    private float[] depth;
    private MascotDraw first, last;
    private boolean disposed;

    public final synchronized void bind(Graphics graphics) {
        if (disposed) return;
        if (graphics == null) throw new NullPointerException();
        if (target != null) throw new IllegalStateException();
        int pixels = targetPixels(graphics);
        if (pixels == 0) throw new IllegalStateException();
        if (depth == null || depth.length != pixels) depth = new float[pixels];
        target = graphics;
    }

    public final synchronized void release(Graphics graphics) {
        if (disposed) return;
        if (graphics == null) throw new NullPointerException();
        if (target != graphics) throw new IllegalArgumentException();
        if (first != null) flush();
        target = null;
    }

    public final void renderPrimitives(Texture texture, int x, int y, FigureLayout layout, Effect3D effect,
            int command, int count, int[] vertices, int[] normals, int[] coordinates, int[] colors) {
        if (disposed) return;
        checkBound();
        if (layout == null || effect == null) throw new NullPointerException();
        enqueue(new MascotDraw(texture, x, y, layout, effect, command, count,
                vertices, normals, coordinates, colors));
    }

    private void enqueue(MascotDraw draw) {
        if (last == null) first = draw;
        else last.next = draw;
        last = draw;
    }

    public final void drawCommandList(Texture texture, int x, int y, FigureLayout layout, Effect3D effect,
            int[] commandList) {
        drawCommandList(new Texture[] {texture}, x, y, layout, effect, commandList);
    }

    public final void drawCommandList(Texture[] textures, int x, int y, FigureLayout layout, Effect3D effect,
            int[] commandList) {
        if (disposed) return;
        checkBound();
        if (textures == null || layout == null || effect == null || commandList == null) throw new NullPointerException();
        Vector commands = MascotCommands.read(textures, x, y, layout, effect, commandList);
        for (int i = 0; i < commands.size(); i++) {
            MascotDraw draw = (MascotDraw) commands.elementAt(i);
            if (draw == null) flush();
            else enqueue(draw);
        }
    }

    public final void renderFigure(Figure figure, int x, int y, FigureLayout layout, Effect3D effect) {
        if (disposed) return;
        checkBound();
        enqueue(new MascotDraw(figure, x, y, layout, effect));
    }

    public final void drawFigure(Figure figure, int x, int y, FigureLayout layout, Effect3D effect) {
        if (disposed) return;
        checkBound();
        draw(new MascotDraw(figure, x, y, layout, effect), true);
    }

    public final void flush() {
        if (disposed) return;
        checkBound();
        MascotDraw draw = first;
        first = last = null;
        boolean clearDepth = true;
        while (draw != null) {
            draw(draw, clearDepth);
            clearDepth = false;
            draw = draw.next;
        }
    }

    private void draw(MascotDraw draw, boolean clearDepth) {
        boolean ok;
        if (draw.model == null) {
            ok = drawBatch(target, depth, draw.state, draw.vertices, draw.normals, draw.coordinates, draw.colors,
                    draw.texture, draw.sphere, clearDepth);
        } else {
            ok = drawModel(target, depth, draw.state, draw.model, draw.postureTable, draw.postureAction,
                    draw.postureFrame, draw.modelTextures, draw.sphere, clearDepth);
        }
        if (!ok) throw new IllegalStateException();
    }

    public final void dispose() {
        disposed = true;
        target = null;
        depth = null;
        first = last = null;
    }

    private void checkBound() {
        if (target == null) throw new IllegalStateException();
    }

    private static native int targetPixels(Graphics target);
    private static native boolean drawBatch(Graphics target, float[] depth, int[] state, int[] vertices,
            int[] normals, int[] coordinates, int[] colors, byte[] texture, byte[] sphere, boolean clearDepth);
    private static native boolean drawModel(Graphics target, float[] depth, int[] state, int[] model,
            int[] postureTable, int postureAction, int postureFrame, Object textures, byte[] sphere, boolean clearDepth);
}
