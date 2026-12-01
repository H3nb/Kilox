// SPDX-License-Identifier: GPL-3.0-only
import com.mascotcapsule.micro3d.v3.*;
import java.io.ByteArrayOutputStream;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class MascotActionProbe extends MIDlet {
    static int done;
    static int numPatterns;
    static int badPatternRejected;
    static int numActions;
    static int numFramesFixed;
    static int leftFrame0;
    static int rightFrame0;
    static int leftFrame1;
    static int rightFrame1;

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

    private static void putMat3x4(ByteArrayOutputStream out, int tx, int ty, int tz) {
        int[] m = { 4096, 0, 0, tx, 0, 4096, 0, ty, 0, 0, 4096, tz };
        for (int i = 0; i < m.length; i++) putU16(out, m[i]);
    }

    private static byte[] buildFlatMbacV4() {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        // Header: "MB", version=4, v_fmt=1, n_fmt=1, p_fmt=3, b_fmt=1
        out.write('M');
        out.write('B');
        putU16(out, 4);
        out.write(1);
        out.write(1);
        out.write(3);
        out.write(1);
        // vertices=4, tex_tris=0, tex_quads=0, num_bones=1, flat_tris=0, flat_quads=1, num_patterns=2
        putU16(out, 4);
        putU16(out, 0);
        putU16(out, 0);
        putU16(out, 1);
        putU16(out, 0);
        putU16(out, 1);
        putU16(out, 2);
        // 4 vertices: left-side quad x in [-6, -2], y in [-2, 2], z = 0
        int[] verts = { -6, -2, 0, -2, -2, 0, -6, 2, 0, -2, 2, 0 };
        for (int i = 0; i < verts.length; i++) putU16(out, verts[i]);
        // 4 authored normals: (0, 0, 4096)
        for (int i = 0; i < 4; i++) {
            putU16(out, 0);
            putU16(out, 0);
            putU16(out, 4096);
        }
        // 1 flat quad: green 0x0000ff00, indices (0, 1, 2, 3)
        putU32(out, 0x0000ff00);
        putU16(out, 0);
        putU16(out, 1);
        putU16(out, 2);
        putU16(out, 3);
        // 1 bone: count=4, parent=-1 (0xffff), identity matrix
        putU16(out, 4);
        putU16(out, 0xffff);
        putMat3x4(out, 0, 0, 0);
        return out.toByteArray();
    }

    private static byte[] buildMtraV3() {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        // Header: "MT", version=3, num_actions=1, num_bones=1
        out.write('M');
        out.write('T');
        putU16(out, 3);
        putU16(out, 1);
        putU16(out, 1);
        // Action 0: num_frames=2, bone 0 track_type=2 (per-frame 3x4)
        putU16(out, 2);
        out.write(2);
        putMat3x4(out, 0, 0, 0); // frame 0: identity
        putMat3x4(out, 8, 0, 0); // frame 1: translate +8 on X (moves quad to x in [2, 6])
        return out.toByteArray();
    }

    protected void startApp() {
        Figure figure = new Figure(buildFlatMbacV4());
        numPatterns = figure.getNumPattern();
        figure.setPattern(3);
        try {
            figure.setPattern(4);
        } catch (IllegalArgumentException expected) {
            badPatternRejected = 1;
        }

        ActionTable action = new ActionTable(buildMtraV3());
        numActions = action.getNumActions();
        numFramesFixed = action.getNumFrames(0);

        Image img = Image.createImage(16, 16);
        Graphics g = img.getGraphics();
        Graphics3D g3d = new Graphics3D();
        FigureLayout layout = new FigureLayout();
        layout.setCenter(8, 8);
        layout.setScale(4096, 4096);
        Effect3D effect = new Effect3D();

        int[] rgb = new int[16 * 16];

        // Frame 0: quad on left (screen x in [2..6], y in [6..10])
        g.setColor(0x000000);
        g.fillRect(0, 0, 16, 16);
        figure.setPosture(action, 0, 0);
        g3d.bind(g);
        g3d.drawFigure(figure, 0, 0, layout, effect);
        g3d.release(g);
        img.getRGB(rgb, 0, 16, 0, 0, 16, 16);
        leftFrame0 = rgb[8 * 16 + 4];
        rightFrame0 = rgb[8 * 16 + 12];

        // Frame 1: bone translated +8 X => quad on right (screen x in [10..14], y in [6..10])
        g.setColor(0x000000);
        g.fillRect(0, 0, 16, 16);
        figure.setPosture(action, 0, 1 << 16);
        g3d.bind(g);
        g3d.drawFigure(figure, 0, 0, layout, effect);
        g3d.release(g);
        img.getRGB(rgb, 0, 16, 0, 0, 16, 16);
        leftFrame1 = rgb[8 * 16 + 4];
        rightFrame1 = rgb[8 * 16 + 12];

        done = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
