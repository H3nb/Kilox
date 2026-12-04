// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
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
import javax.microedition.m3g.IndexBuffer;
import javax.microedition.m3g.Light;
import javax.microedition.m3g.Material;
import javax.microedition.m3g.Mesh;
import javax.microedition.m3g.PolygonMode;
import javax.microedition.m3g.Sprite3D;
import javax.microedition.m3g.Transform;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;
import javax.microedition.m3g.World;

public class M3gWorldProof extends MIDlet {
    public static Image worldImage;
    public static Image nodeImage;
    public static Image drawOrderImage;
    public static Image scopedImage;
    public static Image depthOnlyImage;
    public static Image spritesImage;
    public static int sceneGraphOk;

    public M3gWorldProof() {}

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        World world = new World();
        Background bg = new Background();
        bg.setColor(0xff102030);
        world.setBackground(bg);

        // Put camera inside a translated parent group at z = +2.
        Group camRig = new Group();
        camRig.setTranslation(0.0f, 0.0f, 2.0f);
        Camera cam = new Camera();
        cam.setPerspective(60.0f, 1.0f, 0.5f, 50.0f);
        cam.setUserID(777);
        camRig.addChild(cam);
        world.addChild(camRig);
        world.setActiveCamera(cam);

        // Directional white light attached to world.
        Light light = new Light();
        light.setMode(Light.DIRECTIONAL);
        light.setColor(0x00ffffff);
        light.setIntensity(1.0f);
        world.addChild(light);

        // Shared unit quad geometry (2 submeshes: near & far in one Mesh!).
        VertexArray pos = new VertexArray(8, 3, 2);
        pos.set(0, 8, new short[] {
            // Near red quad at local z = 0 (world z = 0, distance 2 from cam)
            -1, -1, 0,
             1, -1, 0,
            -1,  1, 0,
             1,  1, 0,
            // Far green quad at local z = -4 (scaled by 0.5 -> world z = -2, distance 4 from cam)
            -4, -4, -4,
             4, -4, -4,
            -4,  4, -4,
             4,  4, -4
        });
        VertexArray norms = new VertexArray(8, 3, 1);
        norms.set(0, 8, new byte[] {
            0, 0, 127,  0, 0, 127,  0, 0, 127,  0, 0, 127,
            0, 0, 127,  0, 0, 127,  0, 0, 127,  0, 0, 127
        });
        VertexBuffer vb = new VertexBuffer();
        vb.setPositions(pos, 0.5f, null);
        vb.setNormals(norms);
        vb.setDefaultColor(0xff20c830);

        IndexBuffer nearStrip = new TriangleStripArray(0, new int[] { 4 });
        IndexBuffer farStrip = new TriangleStripArray(4, new int[] { 4 });

        PolygonMode pm = new PolygonMode();
        pm.setCulling(PolygonMode.CULL_BACK);
        pm.setWinding(PolygonMode.WINDING_CCW);
        CompositingMode cm = new CompositingMode();
        cm.setDepthTestEnable(true);
        cm.setDepthWriteEnable(true);

        Material redMat = new Material();
        redMat.setColor(Material.DIFFUSE, 0xfff01414);
        Appearance nearApp = new Appearance();
        nearApp.setMaterial(redMat);
        nearApp.setPolygonMode(pm);
        nearApp.setCompositingMode(cm);

        Appearance farApp = new Appearance();
        farApp.setPolygonMode(pm);
        farApp.setCompositingMode(cm);

        Mesh multiMesh = new Mesh(
            vb,
            new IndexBuffer[] { nearStrip, farStrip },
            new Appearance[] { nearApp, farApp }
        );
        multiMesh.setUserID(888);

        Group sceneGroup = new Group();
        sceneGroup.addChild(multiMesh);
        world.addChild(sceneGroup);

        // Hidden blue mesh closer to camera (z = +1): must NOT render!
        VertexArray hiddenPos = new VertexArray(4, 3, 2);
        hiddenPos.set(0, 4, new short[] { -1, -1, 0,  1, -1, 0,  -1, 1, 0,  1, 1, 0 });
        VertexBuffer hiddenVb = new VertexBuffer();
        hiddenVb.setPositions(hiddenPos, 1.0f, null);
        hiddenVb.setDefaultColor(0xff0000ff);
        Mesh hiddenMesh = new Mesh(hiddenVb, new TriangleStripArray(0, new int[] { 4 }), farApp);
        hiddenMesh.setTranslation(0.0f, 0.0f, 1.0f);
        hiddenMesh.setRenderingEnable(false);
        world.addChild(hiddenMesh);

        // Verify find(), duplicate(), and cycle rejection.
        boolean findOk = world.find(777) == cam && world.find(888) == multiMesh;
        World dup = (World) world.duplicate();
        boolean dupOk = dup.getActiveCamera() != null && dup.getActiveCamera() != cam;
        boolean cycleRejected = false;
        try {
            sceneGroup.addChild(world);
        } catch (IllegalArgumentException e) {
            cycleRejected = true;
        }
        if (findOk && dupOk && cycleRejected) {
            sceneGraphOk = 42;
        }

        // Render full retained World onto 64x64 LCDUI Image.
        worldImage = Image.createImage(64, 64);
        Graphics g = worldImage.getGraphics();
        Graphics3D g3d = Graphics3D.getInstance();
        g3d.bindTarget(g, true, 0);
        g3d.setViewport(0, 0, 64, 64);
        g3d.render(world);
        g3d.releaseTarget();

        // Also test Graphics3D.render(Node, Transform) directly onto a second 64x64 Image.
        nodeImage = Image.createImage(64, 64);
        Graphics g2 = nodeImage.getGraphics();
        g3d.bindTarget(g2, true, 0);
        g3d.setViewport(0, 0, 64, 64);
        g3d.clear(bg);
        Transform nodeTransform = new Transform();
        g3d.render(multiMesh, nodeTransform);
        g3d.releaseTarget();

        paintRenderRules();
        paintSprites();
        Canvas preview = new Preview();
        preview.setFullScreenMode(true);
        Display.getDisplay(this).setCurrent(preview);
    }

    private static final class Preview extends Canvas {
        private boolean touched;

        Preview() {}

        protected void paint(Graphics g) {
            g.setColor(0);
            g.fillRect(0, 0, getWidth(), getHeight());
            g.drawRegion(worldImage, 0, 0, 64, 64, 0, 0, 0, Graphics.TOP | Graphics.LEFT);
            if (touched) {
                g.setColor(0xffffff);
                g.fillRect(70, 0, 1, 1);
            }
        }

        protected void pointerPressed(int x, int y) {
            if (x == getWidth() / 2 && y == getHeight() / 2) {
                touched = true;
                repaint();
            }
        }
    }

    private static void paintRenderRules() {
        Graphics3D g3d = Graphics3D.getInstance();
        Camera camera = new Camera();
        camera.setParallel(2.0f, 1.0f, 1.0f, 20.0f);
        camera.setScope(1);
        g3d.setCamera(camera, null);

        Group drawOrder = new Group();
        Mesh blue = quad(0xff0000ff, new Appearance(), 0, 0, -4, 2);
        CompositingMode alpha = new CompositingMode();
        alpha.setBlending(CompositingMode.ALPHA);
        alpha.setDepthWriteEnable(false);
        Appearance blended = new Appearance();
        blended.setCompositingMode(alpha);
        drawOrder.addChild(quad(0x80ff0000, blended, -0.5f, 0, -2, 1));
        drawOrder.addChild(quad(0x80ff0000, blended, 0.5f, 0, -2, 1));
        drawOrder.addChild(blue);
        Appearance higherLayer = new Appearance();
        higherLayer.setLayer(1);
        drawOrder.addChild(quad(0xff00ff00, higherLayer, 0.5f, 0, -3, 1));
        drawOrderImage = Image.createImage(64, 64);
        g3d.bindTarget(drawOrderImage.getGraphics());
        g3d.clear(null);
        g3d.render(drawOrder, null);
        g3d.releaseTarget();

        Group scoped = new Group();
        scoped.setScope(2);
        scoped.addChild(quad(0xffff0000, new Appearance(), 0, 0, -2, 1));
        Mesh hidden = quad(0xff0000ff, new Appearance(), 0, 0, -1, 1);
        hidden.setScope(2);
        scoped.addChild(hidden);
        scopedImage = Image.createImage(64, 64);
        g3d.bindTarget(scopedImage.getGraphics());
        g3d.clear(null);
        g3d.render(scoped, null);
        drawQuad(g3d, quad(0xff00ff00, new Appearance(), -0.25f, 0, -1, 0.5f), 2);
        g3d.releaseTarget();

        Background depthOnly = new Background();
        depthOnly.setColorClearEnable(false);
        depthOnly.setImage(new Image2D(Image2D.RGB, 1, 1, new byte[] { 0, 0, -1 }));
        depthOnlyImage = Image.createImage(64, 64);
        g3d.bindTarget(depthOnlyImage.getGraphics());
        g3d.clear(null);
        drawQuad(g3d, quad(0xffff0000, new Appearance(), 0, 0, -2, 2), 1);
        g3d.clear(depthOnly);
        drawQuad(g3d, quad(0xff00ff00, new Appearance(), 0, 0, -3, 1), 1);
        g3d.releaseTarget();
    }

    private static void paintSprites() {
        Graphics3D g3d = Graphics3D.getInstance();
        Camera camera = new Camera();
        camera.setPerspective(90.0f, 1.0f, 1.0f, 20.0f);
        g3d.setCamera(camera, null);
        spritesImage = Image.createImage(64, 64);
        g3d.bindTarget(spritesImage.getGraphics());
        g3d.clear(null);

        Image2D image = new Image2D(Image2D.RGB, 3, 2, new byte[] {
            -1, 0, 0,  0, -1, 0,  0, 0, -1,
            -1, -1, 0,  0, -1, -1,  -1, 0, -1
        });
        Appearance app = new Appearance();
        PolygonMode mode = new PolygonMode();
        mode.setCulling(PolygonMode.CULL_FRONT);
        app.setPolygonMode(mode);
        Sprite3D near = new Sprite3D(false, image, app);
        near.setCrop(-1, 0, -4, 2);
        Transform placement = new Transform();
        placement.postTranslate(-1, 0, -2);
        g3d.render(near, placement);

        Sprite3D far = new Sprite3D(false, image, app);
        far.setCrop(-1, 0, 4, -2);
        placement.setIdentity();
        placement.postTranslate(3, 0, -6);
        g3d.render(far, placement);

        Sprite3D scaled = new Sprite3D(true, image, app);
        placement.setIdentity();
        placement.postTranslate(0, 1, -2);
        g3d.render(scaled, placement);
        drawQuad(g3d, quad(0xffffffff, new Appearance(), 0, 0.75f, -1.5f, 0.25f), -1);
        g3d.releaseTarget();
    }

    private static Mesh quad(int color, Appearance app, float x, float y, float z, float size) {
        VertexArray positions = new VertexArray(4, 3, 1);
        positions.set(0, 4, new byte[] { -1, -1, 0,  1, -1, 0,  -1, 1, 0,  1, 1, 0 });
        VertexBuffer vertices = new VertexBuffer();
        vertices.setPositions(positions, size * 0.5f, null);
        vertices.setDefaultColor(color);
        Mesh result = new Mesh(vertices, new TriangleStripArray(0, new int[] { 4 }), app);
        result.setTranslation(x, y, z);
        return result;
    }

    private static void drawQuad(Graphics3D g3d, Mesh quad, int scope) {
        Transform placement = new Transform();
        quad.getCompositeTransform(placement);
        g3d.render(quad.getVertexBuffer(), quad.getIndexBuffer(0), quad.getAppearance(0), placement, scope);
    }
}
