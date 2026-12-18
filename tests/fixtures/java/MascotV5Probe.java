// SPDX-License-Identifier: GPL-3.0-only
import com.mascotcapsule.micro3d.v3.*;
import java.io.ByteArrayOutputStream;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room Mascot Capsule Micro3D V3 guest probe covering P4.3 / E.1 fixes:
 * - Packed MBAC v5 with mixed flat + textured polygons, 3 patterns, and 2 textures
 * - Real MTRA v5 with bone transforms and dynamic-polygon pattern keyframes
 * - Figure.setPattern() override and multi-texture Figure.setTexture(Texture[])
 */
public final class MascotV5Probe extends MIDlet {
    static int done;
    static int numPatterns;
    static int numActions;
    static int pat0CommonFlat;
    static int pat1Tex0Frame0;
    static int pat2Tex1Frame0;
    static int pat1Tex0Frame1;
    static int pat2Tex1Frame1;
    static int overridePat1;
    static int overridePat2;
    static int selectionOk;
    static int patternLimitsOk;
    static int selectedCenter;
    static int selectedRight;

    private static void putU16(ByteArrayOutputStream out, int v) {
        out.write(v & 0xff);
        out.write((v >> 8) & 0xff);
    }

    private static void putU32(ByteArrayOutputStream out, int v) {
        out.write(v & 0xff);
        out.write((v >> 8) & 0xff);
        out.write((v >> 16) & 0xff);
        out.write((v >> 24) & 0xff);
    }

    private static byte[] makeSolidBmp(int r, int g, int b) {
        // 8x8 8-bit paletted BMP (palette 0 = black, palette 1 = (r,g,b))
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int palOff = 14 + 40;
        int pixOff = palOff + 2 * 4;
        int fileSize = pixOff + 8 * 8;
        out.write('B'); out.write('M');
        putU32(out, fileSize);
        putU32(out, 0);
        putU32(out, pixOff);
        putU32(out, 40);
        putU32(out, 8);
        putU32(out, 8);
        putU16(out, 1);
        putU16(out, 8);
        putU32(out, 0);
        putU32(out, 64);
        putU32(out, 0);
        putU32(out, 0);
        putU32(out, 2);
        putU32(out, 0);
        // Palette 0: black; Palette 1: BGR0
        out.write(0); out.write(0); out.write(0); out.write(0);
        out.write(b); out.write(g); out.write(r); out.write(0);
        for (int i = 0; i < 64; i++) out.write(1);
        return out.toByteArray();
    }

    private static void writeBits(byte[] buf, int[] bitPos, int width, int value) {
        for (int i = 0; i < width; i++) {
            int p = bitPos[0] + i;
            buf[p >> 3] |= (byte) (((value >> i) & 1) << (p & 7));
        }
        bitPos[0] += width;
    }

    private static byte[] buildPackedMbacV5(int slots, int patterns) {
        // 12 vertices (ib=4), variable pattern count and one or two texture slots, 1 flat quad (pat 0, blue, left),
        // 1 tex quad on tex 0 (pat 1, red, center), 1 tex quad on tex 1 (pat 2, green, right).
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write('M'); out.write('B');
        putU16(out, 5);
        out.write(2); out.write(0); out.write(3); out.write(1);
        putU16(out, 12); // vertices
        putU16(out, 0);  // tex_tris
        putU16(out, 2);  // tex_quads
        putU16(out, 1);  // bones
        putU16(out, 0);  // flat_tris
        putU16(out, 1);  // flat_quads
        putU16(out, slots);  // num_textures
        putU16(out, patterns);  // num_patterns
        putU16(out, 1);  // num_colors
        // Place the right quad in the last pattern to exercise the highest bit.
        int centerPattern = Math.min(1, patterns - 1);
        for (int pattern = 0; pattern < patterns; pattern++) {
            putU16(out, 0);
            putU16(out, pattern == 0 ? 1 : 0);
            for (int slot = 0; slot < slots; slot++) {
                putU16(out, 0);
                int count = pattern == centerPattern && slot == 0 ? 1 : 0;
                if (pattern == patterns - 1 && slot == slots - 1) count++;
                putU16(out, count);
            }
        }

        // 12 vertices in 1 run (run=11, 8-bit signed)
        out.write(11);
        int[] v = {
            // Quad 0 (left x in [-12,-6], y in [-3,3])
            -12, -3, 0,  -6, -3, 0,  -12, 3, 0,  -6, 3, 0,
            // Quad 1 (center x in [-3,3], y in [-3,3])
            -3, -3, 0,   3, -3, 0,   -3, 3, 0,   3, 3, 0,
            // Quad 2 (right x in [6,12], y in [-3,3])
            6, -3, 0,    12, -3, 0,  6, 3, 0,    12, 3, 0
        };
        for (int i = 0; i < v.length; i++) out.write(v[i] & 0xff);

        // Continuous polygon bitstream
        byte[] polyBuf = new byte[256];
        int[] bp = new int[] { 0 };
        // Flat header: [mat=6, ib=4, col_bits=8, col_id_bits=8, extra=0]
        writeBits(polyBuf, bp, 8, 6);
        writeBits(polyBuf, bp, 8, 4);
        writeBits(polyBuf, bp, 8, 8);
        writeBits(polyBuf, bp, 8, 8);
        writeBits(polyBuf, bp, 8, 0);
        // Palette 0: blue (0, 0, 255)
        writeBits(polyBuf, bp, 8, 0);
        writeBits(polyBuf, bp, 8, 0);
        writeBits(polyBuf, bp, 8, 255);
        // Flat quad 0 (pat 0): mat=0x01 (unlit, double-sided), verts=(0,1,2,3), col=0
        writeBits(polyBuf, bp, 6, 0x01);
        writeBits(polyBuf, bp, 4, 0);
        writeBits(polyBuf, bp, 4, 1);
        writeBits(polyBuf, bp, 4, 2);
        writeBits(polyBuf, bp, 4, 3);
        writeBits(polyBuf, bp, 8, 0);
        // Tex header: [mat=7, ib=4, uv=8, extra=0]
        writeBits(polyBuf, bp, 8, 7);
        writeBits(polyBuf, bp, 8, 4);
        writeBits(polyBuf, bp, 8, 8);
        writeBits(polyBuf, bp, 8, 0);
        // Tex quad 0 (pat 1, tex 0): mat=0x01 (unlit, double-sided), verts=(4,5,6,7)
        writeBits(polyBuf, bp, 7, 0x01);
        writeBits(polyBuf, bp, 4, 4);
        writeBits(polyBuf, bp, 4, 5);
        writeBits(polyBuf, bp, 4, 6);
        writeBits(polyBuf, bp, 4, 7);
        int[] uvs = { 0, 0, 7, 0, 0, 7, 7, 7 };
        for (int i = 0; i < uvs.length; i++) writeBits(polyBuf, bp, 8, uvs[i]);
        // Tex quad 1 (pat 2, tex 1): mat=0x01, verts=(8,9,10,11)
        writeBits(polyBuf, bp, 7, 0x01);
        writeBits(polyBuf, bp, 4, 8);
        writeBits(polyBuf, bp, 4, 9);
        writeBits(polyBuf, bp, 4, 10);
        writeBits(polyBuf, bp, 4, 11);
        for (int i = 0; i < uvs.length; i++) writeBits(polyBuf, bp, 8, uvs[i]);
        out.write(polyBuf, 0, (bp[0] + 7) >> 3);

        // 1 bone (count=12, parent=-1, identity)
        putU16(out, 12);
        putU16(out, 0xffff);
        int[] m = { 4096, 0, 0, 0,  0, 4096, 0, 0,  0, 0, 4096, 0 };
        for (int i = 0; i < m.length; i++) putU16(out, m[i]);
        // 20-byte trailer
        for (int i = 0; i < 20; i++) out.write(0);
        return out.toByteArray();
    }

    private static byte[] buildMtraV5() {
        // 1 action, 1 bone (track type 1 = identity), 2 frames, dynamic polygon keys:
        // frame 0 -> 0x2 (pattern 1), frame 1 -> 0x4 (pattern 2)
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write('M'); out.write('T');
        putU16(out, 5); // version 5
        putU16(out, 1); // actions
        putU16(out, 1); // bones
        int[] w = { 0, 1, 0, 0, 0, 0, 0, 0 };
        for (int i = 0; i < 8; i++) putU16(out, w[i]);
        putU32(out, 2); // hint
        putU16(out, 2); // 2 frames
        out.write(1);   // bone 0: track type 1 (identity)
        putU16(out, 2); // 2 dynamic polygon keys
        putU16(out, 0); putU32(out, 0x2); // frame 0 -> pattern 1
        putU16(out, 1); putU32(out, 0x4); // frame 1 -> pattern 2
        for (int i = 0; i < 20; i++) out.write(0);
        return out.toByteArray();
    }

    private static void renderFigure(Figure fig, Image img, Graphics3D g3d, FigureLayout layout, Effect3D effect) {
        Graphics g = img.getGraphics();
        g.setColor(0x000000);
        g.fillRect(0, 0, 32, 32);
        g3d.bind(g);
        g3d.drawFigure(fig, 0, 0, layout, effect);
        g3d.release(g);
    }

    protected void startApp() {
        Figure fig = new Figure(buildPackedMbacV5(2, 3));
        Texture tRed = new Texture(makeSolidBmp(255, 0, 0), true);
        Texture tGreen = new Texture(makeSolidBmp(0, 255, 0), true);
        fig.setTexture(new Texture[] { tRed, tGreen });
        ActionTable act = new ActionTable(buildMtraV5());

        numPatterns = fig.getNumPattern();
        numActions = act.getNumActions();

        Image img = Image.createImage(32, 32);
        Graphics3D g3d = new Graphics3D();
        FigureLayout layout = new FigureLayout();
        layout.setCenter(16, 16);
        layout.setScale(4096, 4096);
        Effect3D effect = new Effect3D();
        int[] rgb = new int[32 * 32];

        // Frame 0 via MTRA v5: common set (blue left) + pattern 1 (red center), pattern 2 hidden (black right)
        fig.setPosture(act, 0, 0);
        renderFigure(fig, img, g3d, layout, effect);
        img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
        pat0CommonFlat = rgb[16 * 32 + 7];
        pat1Tex0Frame0 = rgb[16 * 32 + 16];
        pat2Tex1Frame0 = rgb[16 * 32 + 25];

        // Frame 1 via MTRA v5: common set (blue left) + pattern 2 (green right), pattern 1 hidden (black center)
        fig.setPosture(act, 0, 1 << 16);
        renderFigure(fig, img, g3d, layout, effect);
        img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
        pat1Tex0Frame1 = rgb[16 * 32 + 16];
        pat2Tex1Frame1 = rgb[16 * 32 + 25];

        // Explicit setPattern(1 << 0 | 1 << 1) = 3 overrides posture -> BOTH pattern 1 (red) AND pattern 2 (green) drawn!
        fig.setPattern(3);
        renderFigure(fig, img, g3d, layout, effect);
        img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
        overridePat1 = rgb[16 * 32 + 16];
        overridePat2 = rgb[16 * 32 + 25];

        for (int slots = 1; slots <= 2; slots++) {
            Figure model = slots == 2 ? fig : new Figure(buildPackedMbacV5(1, 3));
            model.setTexture(new Texture[] {tRed, tGreen});
            model.setPattern(3);
            for (int step = 0; step < 3; step++) {
                int index = step == 1 ? 1 : 0;
                model.selectTexture(index);
                if (model.getTexture() != (index == 0 ? tRed : tGreen)) return;
                renderFigure(model, img, g3d, layout, effect);
                img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
                int center = rgb[16 * 32 + 16];
                int right = rgb[16 * 32 + 25];
                if (slots == 2 && index == 1) {
                    // The V3 manual does not specify remapping of packed v5 slots.
                    selectedCenter = center;
                    selectedRight = right;
                } else {
                    if (center != (index == 0 ? 0xffff0000 : 0xff00ff00)) return;
                    if (right != (slots == 1 ? center : 0xff00ff00)) return;
                }
            }
        }
        selectionOk = 1;
        fig.setPosture(act, 0, 0);
        renderFigure(fig, img, g3d, layout, effect);
        img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
        if (rgb[16 * 32 + 16] != 0xffff0000 || rgb[16 * 32 + 25] != 0xff000000) return;

        // Exercise representable counts without treating either published maximum as normative.
        int[] counts = {1, 2, 3, 32, 33};
        for (int i = 0; i < counts.length; i++) {
            int n = counts[i];
            Figure model = new Figure(buildPackedMbacV5(2, n));
            if (model.getNumPattern() != n) return;
            model.setTexture(new Texture[] {tRed, tGreen});
            model.setPattern(n == 1 ? 0 : 1 << (n - 2));
            renderFigure(model, img, g3d, layout, effect);
            img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
            if (rgb[16 * 32 + 7] != 0xff0000ff || rgb[16 * 32 + 25] != 0xff00ff00) return;
            if (n <= 32) {
                // An unused bit must not activate any optional polygon.
                model.setPattern(0);
                try { model.setPattern(1 << (n - 1)); }
                catch (IllegalArgumentException unusedBitRejected) {}
                renderFigure(model, img, g3d, layout, effect);
                img.getRGB(rgb, 0, 32, 0, 0, 32, 32);
                if (rgb[16 * 32 + 7] != 0xff0000ff) return;
                if (rgb[16 * 32 + 25] != (n == 1 ? 0xff00ff00 : 0xff000000)) return;
                if (rgb[16 * 32 + 16] != (n == 1 ? 0xffff0000 : 0xff000000)) return;
            }
        }
        patternLimitsOk = 1;
        done = 1;
        notifyDestroyed();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
