// SPDX-License-Identifier: GPL-3.0-only
import com.mascotcapsule.micro3d.v3.*;
import java.io.ByteArrayOutputStream;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class MascotContractProbe extends MIDlet {
    static int stage;
    static int done;
    static int affineZeroOk;
    static int affineIdentityOk;
    static int rotationPreservesTranslationOk;
    static int perspectiveBoundsOk;
    static int figureTextureContractOk;
    static int releaseDrainPixel;
    static int flushThenReleasePixel;
    static int rejectedReleasePreservesPendingOk;
    static int emptyReleaseBackgroundPixel;
    static int zeroScaleSpriteRecoveryPixel;
    static int overflowMtraRejectedOk;
    static int checkpointReleasePixel;
    static int lookAtContractOk;

    private static byte[] makeBmp(int rgb) {
        byte[] data = new byte[74];
        data[0] = 'B'; data[1] = 'M';
        put32(data, 2, data.length);
        put32(data, 10, 62);
        put32(data, 14, 40);
        put32(data, 18, 2);
        put32(data, 22, 2);
        data[26] = 1; data[28] = 8;
        put32(data, 34, 12);
        put32(data, 46, 2);
        put32(data, 54, 0);
        put32(data, 58, rgb);
        data[62] = 1; data[63] = 1;
        data[66] = 1; data[67] = 1;
        return data;
    }

    private static void put32(byte[] data, int at, int v) {
        for (int i = 0; i < 4; i++) data[at + i] = (byte) (v >>> (i * 8));
    }

    private static void put16(ByteArrayOutputStream out, int v) {
        out.write(v & 0xff);
        out.write((v >> 8) & 0xff);
    }

    private static int pixel(Image image, int x, int y) {
        int[] p = new int[1];
        image.getRGB(p, 0, 1, x, y, 1, 1);
        return p[0];
    }

    private static boolean checkAffineAndRotations() {
        AffineTrans zero = new AffineTrans();
        int[] elems = new int[12];
        zero.get(elems);
        for (int i = 0; i < 12; i++) {
            if (elems[i] != 0) return false;
        }
        affineZeroOk = 1;

        zero.setIdentity();
        zero.get(elems);
        if (elems[0] != 4096 || elems[5] != 4096 || elems[10] != 4096
                || elems[1] != 0 || elems[3] != 0 || elems[11] != 0) {
            return false;
        }
        affineIdentityOk = 1;

        AffineTrans m = new AffineTrans(
                10, 20, 30, 111,
                40, 50, 60, -222,
                70, 80, 90, 333);
        m.setRotationX(1024);
        if (m.m03 != 111 || m.m13 != -222 || m.m23 != 333) return false;
        Vector3D vx = m.transform(new Vector3D(0, 10, 0));
        if (vx.x != 111 || vx.y != -222 || vx.z != 343) return false;

        m.rotationY(1024);
        if (m.m03 != 111 || m.m13 != -222 || m.m23 != 333) return false;
        Vector3D vy = m.transform(new Vector3D(0, 0, 10));
        if (vy.x != 121 || vy.y != -222 || vy.z != 333) return false;

        m.setRotationZ(-1024);
        if (m.m03 != 111 || m.m13 != -222 || m.m23 != 333) return false;
        Vector3D vz = m.transform(new Vector3D(10, 0, 0));
        if (vz.x != 111 || vz.y != -232 || vz.z != 333) return false;

        m.rotationZ(5120); // wrapped +1024
        if (m.m03 != 111 || m.m13 != -222 || m.m23 != 333) return false;
        Vector3D vw = m.transform(new Vector3D(10, 0, 0));
        if (vw.x != 111 || vw.y != -212 || vw.z != 333) return false;

        m.setRotation(new Vector3D(0, 0, 4096), 1024);
        if (m.m03 != 111 || m.m13 != -222 || m.m23 != 333) return false;
        try {
            m.setRotation(null, 1024);
            return false;
        } catch (NullPointerException expected) {}

        Vector3D dir = new Vector3D(0, 0, 4096);
        Light light = new Light(dir, 4096, 0);
        dir.x = 1234;
        if (light.getParallelLightDirection().x != 0) return false;
        Vector3D gotDir = light.getParallelLightDirection();
        gotDir.y = 999;
        if (light.getParallelLightDirection().y != 0) return false;

        Texture disposedSphere = new Texture(makeBmp(0x00ff00), false);
        disposedSphere.dispose();
        Effect3D eff = new Effect3D();
        try {
            eff.setSphereTexture(disposedSphere);
            return false;
        } catch (IllegalArgumentException expected) {}

        rotationPreservesTranslationOk = 1;
        return true;
    }

    private static boolean checkLookAtContract() {
        AffineTrans view = new AffineTrans();
        view.lookAt(new Vector3D(100, 0, 450), new Vector3D(0, 0, -4096), new Vector3D(0, 4096, 0));
        Vector3D rightPt = view.transform(new Vector3D(110, 0, 0));
        if (rightPt.x != 10 || rightPt.y != 0 || rightPt.z != 450) return false;
        Vector3D upPt = view.transform(new Vector3D(100, 10, 0));
        if (upPt.x != 0 || upPt.y != -10 || upPt.z != 450) return false;
        lookAtContractOk = 1;
        return true;
    }

    private static boolean checkFigureLayout() {
        FigureLayout layout = new FigureLayout();
        AffineTrans a0 = new AffineTrans();
        a0.setIdentity();
        a0.m03 = 5;
        AffineTrans a1 = new AffineTrans();
        a1.setIdentity();
        a1.m03 = 9;
        AffineTrans[] arr = new AffineTrans[] { a0, a1 };
        layout.setAffineTrans(arr);
        arr[0] = a1;
        layout.selectAffineTrans(0);
        if (layout.getAffineTrans() != a0) return false;
        layout.selectAffineTrans(1);
        if (layout.getAffineTrans() != a1) return false;
        try {
            layout.setAffineTrans((AffineTrans[]) null);
            return false;
        } catch (NullPointerException expected) {}

        layout.setPerspective(1, 32767, 1);
        layout.setPerspective(32766, 32767, 2047);
        layout.setParallelSize(0, 0);
        layout.setPerspective(10, 100, 0, 0);
        layout.setPerspective(2, 50, 512);

        int[][] badFov = {
            { 0, 10, 512 },
            { 32767, 32768, 512 },
            { 10, 10, 512 },
            { 10, 5, 512 },
            { 10, 32768, 512 },
            { 1, 2, 0 },
            { 1, 2, 2048 },
        };
        for (int i = 0; i < badFov.length; i++) {
            try {
                layout.setPerspective(badFov[i][0], badFov[i][1], badFov[i][2]);
                return false;
            } catch (IllegalArgumentException expected) {}
        }
        try {
            layout.setPerspective(10, 50, -1, 10);
            return false;
        } catch (IllegalArgumentException expected) {}
        try {
            layout.setParallelSize(10, -1);
            return false;
        } catch (IllegalArgumentException expected) {}

        // Verify failed calls did not alter center or valid selection
        layout.setCenter(3, 4);
        if (layout.getCenterX() != 3 || layout.getCenterY() != 4 || layout.getAffineTrans() != a1) {
            return false;
        }
        perspectiveBoundsOk = 1;
        return true;
    }

    private static boolean checkFigureTextures() {
        ByteArrayOutputStream mbac = new ByteArrayOutputStream();
        mbac.write('M'); mbac.write('B');
        put16(mbac, 4);
        mbac.write(1); mbac.write(1); mbac.write(3); mbac.write(1);
        put16(mbac, 3); put16(mbac, 0); put16(mbac, 0); put16(mbac, 1);
        put16(mbac, 1); put16(mbac, 0); put16(mbac, 1);
        int[] verts = { 0, 0, 0, 4, 0, 0, 0, 4, 0 };
        for (int i = 0; i < verts.length; i++) put16(mbac, verts[i]);
        for (int i = 0; i < 3; i++) { put16(mbac, 0); put16(mbac, 0); put16(mbac, 4096); }
        mbac.write(0); mbac.write(0); mbac.write(0xff); mbac.write(0);
        put16(mbac, 0); put16(mbac, 1); put16(mbac, 2);
        put16(mbac, 3); put16(mbac, 0xffff);
        int[] id = { 4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0 };
        for (int i = 0; i < id.length; i++) put16(mbac, id[i]);

        Figure figure = new Figure(mbac.toByteArray());
        Texture modelTex = new Texture(makeBmp(0x00ff0000), true);
        Texture envTex = new Texture(makeBmp(0x0000ff00), false);
        figure.setTexture(modelTex);

        try {
            figure.setTexture((Texture) null);
            return false;
        } catch (NullPointerException expected) {}
        if (figure.getTexture() != modelTex) return false;

        try {
            figure.setTexture((Texture[]) null);
            return false;
        } catch (NullPointerException expected) {}
        if (figure.getTexture() != modelTex) return false;

        try {
            figure.setTexture(new Texture[] { modelTex, null });
            return false;
        } catch (NullPointerException expected) {}
        if (figure.getTexture() != modelTex) return false;

        try {
            figure.setTexture(new Texture[] { modelTex, envTex });
            return false;
        } catch (IllegalArgumentException expected) {}
        if (figure.getTexture() != modelTex) return false;

        figure.setTexture(new Texture[0]);
        if (figure.getNumTextures() != 0 || figure.getTexture() != null) return false;

        figureTextureContractOk = 1;
        return true;
    }

    private static boolean checkOverflowMtra() {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write('M'); out.write('T');
        put16(out, 3);
        put16(out, 1);
        put16(out, 4000);
        put16(out, 65535);
        for (int i = 0; i < 4000; i++) out.write(0);
        try {
            new ActionTable(out.toByteArray());
            return false;
        } catch (IllegalArgumentException expected) {
            overflowMtraRejectedOk = 1;
            return true;
        }
    }

    protected void startApp() {
        if (!checkAffineAndRotations()) return;
        if (!checkLookAtContract()) return;
        if (!checkFigureLayout()) return;
        if (!checkFigureTextures()) return;
        if (!checkOverflowMtra()) return;

        Effect3D effect = new Effect3D();
        FigureLayout layout = new FigureLayout(null, 4096, 4096, 0, 0);
        int[] quadVerts = { 0, 0, 0, 12, 0, 0, 12, 12, 0, 0, 12, 0 };

        // 1. Release drains pending queue when not explicitly flushed
        Image imgA = Image.createImage(16, 16);
        Graphics gA = imgA.getGraphics();
        gA.setColor(0x000000);
        gA.fillRect(0, 0, 16, 16);
        Graphics3D g3d = new Graphics3D();
        g3d.bind(gA);
        g3d.renderPrimitives(null, 0, 0, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_COLOR_PER_COMMAND,
                1, quadVerts, null, null, new int[] { 0xff0000 });
        g3d.release(gA);
        releaseDrainPixel = pixel(imgA, 6, 6);

        // 2. Explicit flush followed by release blends only once
        gA.setColor(0x000000);
        gA.fillRect(0, 0, 16, 16);
        g3d.bind(gA);
        g3d.renderPrimitives(null, 0, 0, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_COLOR_PER_COMMAND | Graphics3D.PATTR_BLEND_HALF,
                1, quadVerts, null, null, new int[] { 0xffffff });
        g3d.flush();
        g3d.release(gA);
        flushThenReleasePixel = pixel(imgA, 6, 6);

        // 3. Rejected release(null) and release(other) preserve target & pending draw
        Image imgB = Image.createImage(16, 16);
        Graphics gB = imgB.getGraphics();
        gB.setColor(0x0000ff);
        gB.fillRect(0, 0, 16, 16);
        gA.setColor(0x000000);
        gA.fillRect(0, 0, 16, 16);
        g3d.bind(gA);
        g3d.renderPrimitives(null, 0, 0, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_COLOR_PER_COMMAND,
                1, quadVerts, null, null, new int[] { 0x00ff00 });
        boolean npe = false, iae = false;
        try { g3d.release(null); } catch (NullPointerException expected) { npe = true; }
        try { g3d.release(gB); } catch (IllegalArgumentException expected) { iae = true; }
        if (npe && iae && pixel(imgB, 6, 6) == 0xff0000ff) {
            rejectedReleasePreservesPendingOk = 1;
        }
        g3d.release(gA);
        if (pixel(imgA, 6, 6) != 0xff00ff00) rejectedReleasePreservesPendingOk = 0;

        // 4. Empty release does not alter 2D background
        g3d.bind(gB);
        g3d.release(gB);
        emptyReleaseBackgroundPixel = pixel(imgB, 6, 6);

        // 5. Zero-scale pixel sprite does not crash VM, and subsequent valid draw succeeds
        FigureLayout zeroScale = new FigureLayout(null, 0, 0, 8, 8);
        g3d.bind(gA);
        g3d.renderPrimitives(null, 0, 0, zeroScale, effect,
                Graphics3D.PRIMITVE_POINT_SPRITES | Graphics3D.PDATA_POINT_SPRITE_PARAMS_PER_FACE,
                1, new int[] { 0, 0, 0 }, null,
                new int[] { 8, 8, 0, 0, 0, 8, 8, Graphics3D.POINT_SPRITE_PIXEL_SIZE }, null);
        g3d.flush();
        gA.setColor(0x000000);
        gA.fillRect(0, 0, 16, 16);
        g3d.renderPrimitives(null, 0, 0, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_COLOR_PER_COMMAND,
                1, quadVerts, null, null, new int[] { 0x123456 });
        g3d.release(gA);
        zeroScaleSpriteRecoveryPixel = pixel(imgA, 6, 6);

        // 6. Checkpoint/restore with queued draw before release
        Image imgC = Image.createImage(16, 16);
        Graphics gC = imgC.getGraphics();
        gC.setColor(0x000000);
        gC.fillRect(0, 0, 16, 16);
        g3d.bind(gC);
        g3d.renderPrimitives(null, 0, 0, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_COLOR_PER_COMMAND,
                1, quadVerts, null, null, new int[] { 0xabcdef });
        stage = 1;
        try { Thread.sleep(5); } catch (InterruptedException unexpected) { return; }
        g3d.release(gC);
        checkpointReleasePixel = pixel(imgC, 6, 6);
        g3d.dispose();
        done = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
