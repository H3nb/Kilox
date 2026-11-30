// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;
import javax.microedition.m3g.Appearance;
import javax.microedition.m3g.Background;
import javax.microedition.m3g.Camera;
import javax.microedition.m3g.CompositingMode;
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.Group;
import javax.microedition.m3g.Image2D;
import javax.microedition.m3g.Loader;
import javax.microedition.m3g.Mesh;
import javax.microedition.m3g.MorphingMesh;
import javax.microedition.m3g.Object3D;
import javax.microedition.m3g.PolygonMode;
import javax.microedition.m3g.RayIntersection;
import javax.microedition.m3g.SkinnedMesh;
import javax.microedition.m3g.Sprite3D;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;
import javax.microedition.m3g.World;

public class M3gLoaderAnimProof extends MIDlet {
    public static Image loadedImage;
    public static Image advancedImage;
    public static int framingOk;
    public static int pngFormatOk;
    public static int loaderOk;
    public static int pickOk;
    public static int skinnedMorphSpriteOk;

    public M3gLoaderAnimProof() {}

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        checkFileFraming();
        checkPngFormats();

        // 1. Load zlib-compressed .m3g binary file, animate to t=500 (center), pick & render!
        try {
            Object3D[] roots = Loader.load("/scene.m3g");
            if (roots != null && roots.length == 1 && roots[0] instanceof World) {
                World world = (World) roots[0];
                world.animate(500);

                // Ray-pick center of screen through world's active camera.
                RayIntersection ri = new RayIntersection();
                boolean hit = world.pick(-1, 0.5f, 0.5f, world.getActiveCamera(), ri);
                if (hit && ri.getIntersected() instanceof Mesh
                    && ri.getDistance() > 0.0f && ri.getNormalZ() > 0.9f) {
                    pickOk = 42;
                }

                loadedImage = Image.createImage(64, 64);
                Graphics g = loadedImage.getGraphics();
                Graphics3D g3d = Graphics3D.getInstance();
                g3d.bindTarget(g, true, 0);
                g3d.setViewport(0, 0, 64, 64);
                g3d.render(world);
                g3d.releaseTarget();
                loaderOk = 42;
            }
        } catch (IOException e) {
            loaderOk = -1;
        }

        // 2. Test SkinnedMesh + MorphingMesh + Sprite3D in a World.
        World w2 = new World();
        Background bg = new Background();
        bg.setColor(0xff102030);
        w2.setBackground(bg);

        Camera cam = new Camera();
        cam.setPerspective(60.0f, 1.0f, 0.5f, 50.0f);
        cam.setTranslation(0.0f, 0.0f, 3.0f);
        w2.addChild(cam);
        w2.setActiveCamera(cam);

        PolygonMode pm = new PolygonMode();
        pm.setCulling(PolygonMode.CULL_NONE);
        CompositingMode cm = new CompositingMode();
        Appearance app = new Appearance();
        app.setPolygonMode(pm);
        app.setCompositingMode(cm);

        // SkinnedMesh: quad initially at x = -4, bone translates it by +4 to center (x=0, z=0)
        VertexArray skinPos = new VertexArray(4, 3, 2);
        skinPos.set(0, 4, new short[] {
            -9, -1, 0,
            -7, -1, 0,
            -9,  1, 0,
            -7,  1, 0
        });
        VertexBuffer skinVb = new VertexBuffer();
        skinVb.setPositions(skinPos, 0.5f, null);
        skinVb.setDefaultColor(0xff20d040);
        Group skeleton = new Group();
        Group bone = new Group();
        skeleton.addChild(bone);
        SkinnedMesh skinned = new SkinnedMesh(skinVb, new TriangleStripArray(0, new int[] { 4 }), app, skeleton);
        skinned.addTransform(bone, 1, 0, 4);
        bone.setTranslation(4.0f, 0.0f, 0.0f);
        w2.addChild(skinned);

        // MorphingMesh: base quad at z = -1, morphed target shifts it to z = 0.5 (closer!)
        VertexArray basePos = new VertexArray(4, 3, 2);
        basePos.set(0, 4, new short[] { -1, -1, -2,  1, -1, -2,  -1, 1, -2,  1, 1, -2 });
        VertexArray tgtPos = new VertexArray(4, 3, 2);
        tgtPos.set(0, 4, new short[] { -1, -1, 1,  1, -1, 1,  -1, 1, 1,  1, 1, 1 });
        VertexBuffer baseVb = new VertexBuffer();
        baseVb.setPositions(basePos, 0.5f, null);
        baseVb.setDefaultColor(0xff3060f0);
        VertexBuffer tgtVb = new VertexBuffer();
        tgtVb.setPositions(tgtPos, 0.5f, null);
        MorphingMesh morphed = new MorphingMesh(
            baseVb,
            new VertexBuffer[] { tgtVb },
            new TriangleStripArray(0, new int[] { 4 }),
            app
        );
        morphed.setWeights(new float[] { 1.0f });
        morphed.setTranslation(-1.2f, 0.0f, 0.0f);
        w2.addChild(morphed);

        // Sprite3D: yellow 2x2 billboard at x = +1.2, z = 0.0
        byte[] yellowPx = new byte[] {
            (byte) 250, (byte) 220, 20,  (byte) 250, (byte) 220, 20,
            (byte) 250, (byte) 220, 20,  (byte) 250, (byte) 220, 20
        };
        Image2D spImg = new Image2D(Image2D.RGB, 2, 2, yellowPx);
        Sprite3D sprite = new Sprite3D(true, spImg, app);
        sprite.setTranslation(1.2f, 0.0f, 0.0f);
        w2.addChild(sprite);

        advancedImage = Image.createImage(64, 64);
        Graphics g2 = advancedImage.getGraphics();
        Graphics3D g3d = Graphics3D.getInstance();
        g3d.bindTarget(g2, true, 0);
        g3d.setViewport(0, 0, 64, 64);
        g3d.render(w2);
        g3d.releaseTarget();
        skinnedMorphSpriteOk = 42;
    }

    private void checkFileFraming() {
        try {
            InputStream source = getClass().getResourceAsStream("/scene.m3g");
            int length = source.available();
            int offset = 7;
            byte[] packed = new byte[offset + length + 20];
            int copied = 0;
            while (copied < length) {
                int n = source.read(packed, offset + copied, length - copied);
                if (n <= 0) throw new IOException();
                copied += n;
            }
            source.close();

            Object3D[] roots = Loader.load(packed, offset);
            if (roots.length != 1 || !(roots[0] instanceof World)) return;

            // The second section declares a size larger than the actual inflation.
            packed[offset + 47 + 5]++;
            try {
                Loader.load(packed, offset);
            } catch (IOException expected) {
                packed[offset + 47 + 5]--;
                // The file header declares a size shorter than the header section.
                packed[offset + 29] = 1;
                packed[offset + 30] = 0;
                try {
                    Loader.load(packed, offset);
                } catch (IOException truncated) {
                    framingOk = 42;
                }
            }
        } catch (IOException e) {
            framingOk = -1;
        }
    }

    private static void checkPngFormats() {
        try {
            if (((Image2D) Loader.load("/rgb.png")[0]).getFormat() == Image2D.RGB
                && ((Image2D) Loader.load("/grayscale.png")[0]).getFormat() == Image2D.LUMINANCE
                && ((Image2D) Loader.load("/transparent.png")[0]).getFormat() == Image2D.LUMINANCE_ALPHA) {
                pngFormatOk = 42;
            }
        } catch (IOException e) {
            pngFormatOk = -1;
        }
    }
}
