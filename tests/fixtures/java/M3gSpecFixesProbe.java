// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.m3g.*;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room JSR-184 M3G 1.1 regression probe covering P4.3 fixes:
 * - SkinnedMesh normal skinning + getBoneVertices normalization/merging/descendant validation
 * - MorphingMesh normal/color/texcoord morphing + short MORPH_WEIGHTS animation track
 * - Group.pick / RayIntersection texcoords, vertex normals, PolygonMode culling, null-Appearance skip,
 *   and camera-space Sprite3D picking with alphaThreshold & depth ordering
 * - Sprite3D null-Appearance render safety
 * - Object3D.animate AnimationController weight suppression & multi-track blending
 * - Loader ExternalReference relative URI normalization (..\ and ./)
 */
public final class M3gSpecFixesProbe extends MIDlet {
    static int skinnedBoneVerticesOk;
    static int skinnedNormalsOk;
    static int morphAttrsOk;
    static int morphAnimShortOk;
    static int pickMeshTexNormCullOk;
    static int pickSpriteOk;
    static int nullSpriteRenderOk;
    static int animWeightBlendOk;
    static int loaderExtRefOk;
    static int allOk;

    private static VertexBuffer makeQuadVB(
        byte[] pos, byte[] norm, byte[] colors, byte[] uv
    ) {
        VertexBuffer vb = new VertexBuffer();
        VertexArray vaPos = new VertexArray(4, 3, 1);
        vaPos.set(0, 4, pos);
        vb.setPositions(vaPos, 1.0f, null);
        if (norm != null) {
            VertexArray vaNorm = new VertexArray(4, 3, 1);
            vaNorm.set(0, 4, norm);
            vb.setNormals(vaNorm);
        }
        if (colors != null) {
            VertexArray vaCol = new VertexArray(4, 3, 1);
            vaCol.set(0, 4, colors);
            vb.setColors(vaCol);
        }
        if (uv != null) {
            VertexArray vaUv = new VertexArray(4, 2, 1);
            vaUv.set(0, 4, uv);
            vb.setTexCoords(0, vaUv, 1.0f, null);
        }
        return vb;
    }

    private static int renderCenterPixel(World world) {
        Image img = Image.createImage(32, 32);
        Graphics g = img.getGraphics();
        Graphics3D g3d = Graphics3D.getInstance();
        g3d.bindTarget(g, true, 0);
        try {
            g3d.render(world);
        } finally {
            g3d.releaseTarget();
        }
        int[] rgb = new int[1];
        img.getRGB(rgb, 0, 1, 16, 16, 1, 1);
        return rgb[0];
    }

    private static World makeBaseWorld() {
        World w = new World();
        Camera cam = new Camera();
        cam.setParallel(4.0f, 1.0f, 0.1f, 20.0f);
        cam.setTranslation(0.0f, 0.0f, 5.0f);
        w.addChild(cam);
        w.setActiveCamera(cam);
        Background bg = new Background();
        bg.setColor(0xff000000);
        w.setBackground(bg);
        return w;
    }

    protected void startApp() {
        testSkinnedMesh();
        testMorphingMesh();
        testPicking();
        testNullSpriteAndAnimWeights();
        testLoaderExternalRef();
        if (skinnedBoneVerticesOk == 1
            && skinnedNormalsOk == 1
            && morphAttrsOk == 1
            && morphAnimShortOk == 1
            && pickMeshTexNormCullOk == 1
            && pickSpriteOk == 1
            && nullSpriteRenderOk == 1
            && animWeightBlendOk == 1
            && loaderExtRefOk == 1) {
            allOk = 42;
        }
        notifyDestroyed();
    }

    private static void testSkinnedMesh() {
        byte[] pos = { -2, -2, 0,  2, -2, 0,  -2, 2, 0,  2, 2, 0 };
        byte[] norm = { 0, 0, 127,  0, 0, 127,  0, 0, 127,  0, 0, 127 };
        VertexBuffer vb = makeQuadVB(pos, norm, null, null);
        IndexBuffer ib = new TriangleStripArray(0, new int[] { 4 });

        Appearance app = new Appearance();
        Material mat = new Material();
        mat.setColor(Material.AMBIENT, 0x000000);
        mat.setColor(Material.DIFFUSE, 0xffffffff);
        app.setMaterial(mat);
        PolygonMode pm = new PolygonMode();
        pm.setCulling(PolygonMode.CULL_NONE);
        app.setPolygonMode(pm);

        Group skel = new Group();
        Group boneA = new Group();
        Group boneB = new Group();
        skel.addChild(boneA);
        skel.addChild(boneB);
        Group outsider = new Group();

        SkinnedMesh sm = new SkinnedMesh(vb, ib, app, skel);
        // Add duplicate entries for boneA on vertices 0..4 (weights 1 + 2 = 3) and boneB (weight 1) -> normalized 0.75 / 0.25.
        sm.addTransform(boneA, 1, 0, 4);
        sm.addTransform(boneA, 2, 0, 4);
        sm.addTransform(boneB, 1, 0, 4);

        boolean rejectedOutsider = false;
        try {
            sm.getBoneVertices(outsider, null, null);
        } catch (IllegalArgumentException expected) {
            rejectedOutsider = true;
        }
        int cntA = sm.getBoneVertices(boneA, null, null);
        int[] idxA = new int[cntA];
        float[] wA = new float[cntA];
        sm.getBoneVertices(boneA, idxA, wA);
        int cntB = sm.getBoneVertices(boneB, null, null);
        float[] wB = new float[cntB];
        sm.getBoneVertices(boneB, null, wB);
        if (rejectedOutsider && cntA == 4 && cntB == 4
            && Math.abs(wA[0] - 0.75f) < 1e-4f
            && Math.abs(wB[0] - 0.25f) < 1e-4f) {
            skinnedBoneVerticesOk = 1;
        }

        // Now test normal skinning: light from +Z; at rest normal is +Z (bright white).
        // Rotate bone by +60 deg around Y (with 100% weight on single bone) -> cos(60) = 0.5 -> gray ~128!
        Group skel2 = new Group();
        Group bone = new Group();
        skel2.addChild(bone);
        SkinnedMesh litSkin = new SkinnedMesh(vb, ib, app, skel2);
        litSkin.addTransform(bone, 1, 0, 4);

        World w = makeBaseWorld();
        Light dir = new Light();
        dir.setMode(Light.DIRECTIONAL);
        dir.setColor(0xffffff);
        dir.setIntensity(1.0f);
        // Default light direction is -Z (from +Z toward origin), so +Z normal gets dot = 1.0.
        w.addChild(dir);
        w.addChild(litSkin);

        int pxRest = renderCenterPixel(w) & 0xff;
        // Rotate bone 60 degrees around Y -> normal rotates away from +Z so cos(60) = 0.5.
        bone.setOrientation(60.0f, 0.0f, 1.0f, 0.0f);
        int pxRot = renderCenterPixel(w) & 0xff;
        if (pxRest >= 245 && pxRot >= 115 && pxRot <= 145) {
            skinnedNormalsOk = 1;
        }
    }

    private static void testMorphingMesh() {
        byte[] pos = { -2, -2, 0,  2, -2, 0,  -2, 2, 0,  2, 2, 0 };
        byte[] normBase = { 0, 0, 127,  0, 0, 127,  0, 0, 127,  0, 0, 127 };
        byte[] normTarget = { 127, 0, 0,  127, 0, 0,  127, 0, 0,  127, 0, 0 };
        byte[] colBase = { (byte) 200, 0, 0,  (byte) 200, 0, 0,  (byte) 200, 0, 0,  (byte) 200, 0, 0 };
        byte[] colTarget = { 0, 0, (byte) 200,  0, 0, (byte) 200,  0, 0, (byte) 200,  0, 0, (byte) 200 };
        byte[] uvBase = { 0, 0,  0, 0,  0, 0,  0, 0 };
        byte[] uvTarget = { 1, 0,  1, 0,  1, 0,  1, 0 };

        VertexBuffer base = makeQuadVB(pos, normBase, colBase, uvBase);
        VertexBuffer target0 = makeQuadVB(pos, normTarget, colTarget, uvTarget);
        VertexBuffer target1 = makeQuadVB(pos, normBase, colBase, uvBase);
        IndexBuffer ib = new TriangleStripArray(0, new int[] { 4 });

        // 2x1 RGB texture: left texel = white (255,255,255), right texel = green (0,255,0).
        Image2D img = new Image2D(Image2D.RGB, 2, 1, new byte[] {
            (byte) 255, (byte) 255, (byte) 255,
            0, (byte) 255, 0
        });
        Texture2D tex = new Texture2D(img);
        tex.setFiltering(Texture2D.FILTER_BASE_LEVEL, Texture2D.FILTER_NEAREST);
        tex.setWrapping(Texture2D.WRAP_CLAMP, Texture2D.WRAP_CLAMP);

        // 1) Color morphing test (weight 0.5 -> (100, 0, 100))
        Appearance appCol = new Appearance();
        MorphingMesh mmCol = new MorphingMesh(base, new VertexBuffer[] { target0, target1 }, ib, appCol);
        mmCol.setWeights(new float[] { 0.5f, 0.0f });
        World wCol = makeBaseWorld();
        wCol.addChild(mmCol);
        int colPx = renderCenterPixel(wCol);
        int cr = (colPx >> 16) & 0xff;
        int cb = colPx & 0xff;

        // 2) Normal morphing test (weight 1.0 -> normal becomes +X perpendicular to +Z light -> dark!)
        VertexBuffer baseLit = makeQuadVB(pos, normBase, null, null);
        VertexBuffer targetLit = makeQuadVB(pos, normTarget, null, null);
        Appearance appLit = new Appearance();
        Material mat = new Material();
        mat.setColor(Material.AMBIENT, 0x000000);
        mat.setColor(Material.DIFFUSE, 0xffffffff);
        appLit.setMaterial(mat);
        MorphingMesh mmLit = new MorphingMesh(baseLit, new VertexBuffer[] { targetLit }, ib, appLit);
        World wLit = makeBaseWorld();
        Light dir = new Light();
        dir.setMode(Light.DIRECTIONAL);
        dir.setColor(0xffffff);
        dir.setIntensity(1.0f);
        wLit.addChild(dir);
        wLit.addChild(mmLit);
        int lit0 = renderCenterPixel(wLit) & 0xff;
        mmLit.setWeights(new float[] { 1.0f });
        int lit1 = renderCenterPixel(wLit) & 0xff;

        // 3) Texcoord morphing test (weight 0 -> white texel, weight 1 -> green texel)
        VertexBuffer baseTex = makeQuadVB(pos, null, null, uvBase);
        VertexBuffer targetTex = makeQuadVB(pos, null, null, uvTarget);
        Appearance appTex = new Appearance();
        appTex.setTexture(0, tex);
        MorphingMesh mmTex = new MorphingMesh(baseTex, new VertexBuffer[] { targetTex }, ib, appTex);
        World wTex = makeBaseWorld();
        wTex.addChild(mmTex);
        int tx0 = renderCenterPixel(wTex);
        mmTex.setWeights(new float[] { 1.0f });
        int tx1 = renderCenterPixel(wTex);

        if (cr >= 95 && cr <= 105 && cb >= 95 && cb <= 105
            && lit0 >= 245 && lit1 <= 10
            && tx0 == 0xffffffff && tx1 == 0xff00ff00) {
            morphAttrsOk = 1;
        }

        // 4) Short MORPH_WEIGHTS animation track (1 component on a 2-target MorphingMesh) zeros weight[1].
        mmCol.setWeights(new float[] { 0.1f, 0.9f });
        KeyframeSequence seq = new KeyframeSequence(1, 1, KeyframeSequence.STEP);
        seq.setKeyframe(0, 0, new float[] { 0.6f });
        seq.setDuration(10);
        AnimationController ctrl = new AnimationController();
        AnimationTrack track = new AnimationTrack(seq, AnimationTrack.MORPH_WEIGHTS);
        track.setController(ctrl);
        mmCol.addAnimationTrack(track);
        mmCol.animate(0);
        float[] gotW = new float[2];
        mmCol.getWeights(gotW);
        if (Math.abs(gotW[0] - 0.6f) < 1e-4f && Math.abs(gotW[1]) < 1e-4f) {
            morphAnimShortOk = 1;
        }
    }

    private static void testPicking() {
        // CCW quad at z=0 with UV [0..1]x[0..1] and slanted vertex normals (0, 127, 0)
        byte[] pos = { -2, -2, 0,  2, -2, 0,  -2, 2, 0,  2, 2, 0 };
        byte[] norm = { 0, 127, 0,  0, 127, 0,  0, 127, 0,  0, 127, 0 };
        byte[] uv = { 0, 0,  1, 0,  0, 1,  1, 1 };
        VertexBuffer vb = makeQuadVB(pos, norm, null, uv);
        IndexBuffer ib = new TriangleStripArray(0, new int[] { 4 });

        Appearance app = new Appearance();
        Image2D img = new Image2D(Image2D.RGB, 1, 1, new byte[] { 10, 20, 30 });
        Texture2D tex = new Texture2D(img);
        tex.setScale(2.0f, 4.0f, 1.0f);
        app.setTexture(0, tex);

        Mesh mesh = new Mesh(vb, ib, app);
        Group root = new Group();
        root.addChild(mesh);

        // Front hit (from z=+5 towards -Z) at center -> uv=(0.5, 0.5) * (2, 4) = (1.0, 2.0), normal=(0, 1, 0)
        RayIntersection ri = new RayIntersection();
        boolean frontHit = root.pick(-1, 0.0f, 0.0f, 5.0f, 0.0f, 0.0f, -1.0f, ri);
        boolean texNormOk = frontHit
            && ri.getIntersected() == mesh
            && Math.abs(ri.getTextureS(0) - 1.0f) < 1e-3f
            && Math.abs(ri.getTextureT(0) - 2.0f) < 1e-3f
            && Math.abs(ri.getNormalY() - 1.0f) < 1e-3f;

        // Back-face hit (from z=-5 towards +Z) must be culled by default CULL_BACK!
        boolean backCulled = !root.pick(-1, 0.0f, 0.0f, -5.0f, 0.0f, 0.0f, 1.0f, ri);
        // With CULL_NONE, back-face hit succeeds!
        PolygonMode pm = new PolygonMode();
        pm.setCulling(PolygonMode.CULL_NONE);
        app.setPolygonMode(pm);
        boolean backUnculled = root.pick(-1, 0.0f, 0.0f, -5.0f, 0.0f, 0.0f, 1.0f, ri);
        // Null appearance submesh is skipped!
        mesh.setAppearance(0, null);
        boolean nullAppSkipped = !root.pick(-1, 0.0f, 0.0f, 5.0f, 0.0f, 0.0f, -1.0f, ri);

        if (texNormOk && backCulled && backUnculled && nullAppSkipped) {
            pickMeshTexNormCullOk = 1;
        }

        // Camera-space Sprite3D picking with alphaThreshold & depth ordering against Mesh!
        World w = makeBaseWorld();
        // 2x1 RGBA sprite image: left texel transparent (alpha=0), right texel opaque (alpha=255)
        Image2D spImg = new Image2D(Image2D.RGBA, 2, 1, new byte[] {
            (byte) 255, 0, 0, 0,
            0, (byte) 255, 0, (byte) 255
        });
        Appearance spApp = new Appearance();
        CompositingMode cm = new CompositingMode();
        cm.setAlphaThreshold(0.5f);
        spApp.setCompositingMode(cm);
        Sprite3D sprite = new Sprite3D(true, spImg, spApp);
        sprite.setScale(2.0f, 2.0f, 1.0f);
        sprite.setTranslation(0.0f, 0.0f, 1.0f); // Closer to camera (z=5) than mesh at z=0!
        w.addChild(sprite);

        Appearance meshApp2 = new Appearance();
        Mesh backMesh = new Mesh(vb, ib, meshApp2);
        w.addChild(backMesh);

        RayIntersection spRi = new RayIntersection();
        // Right half of sprite (x=0.60, y=0.50) has opaque texel -> hits sprite (closer than backMesh)!
        boolean hitOpaque = w.pick(-1, 0.60f, 0.50f, w.getActiveCamera(), spRi)
            && spRi.getIntersected() == sprite;
        // Left half of sprite (x=0.40, y=0.50) has alpha=0 < threshold 0.5 -> passes through sprite and hits backMesh!
        boolean passThroughAlpha = w.pick(-1, 0.40f, 0.50f, w.getActiveCamera(), spRi)
            && spRi.getIntersected() == backMesh;
        if (hitOpaque && passThroughAlpha) {
            pickSpriteOk = 1;
        }
    }

    private static void testNullSpriteAndAnimWeights() {
        World w = makeBaseWorld();
        Image2D img = new Image2D(Image2D.RGB, 2, 2, new byte[12]);
        Sprite3D nullAppSprite = new Sprite3D(true, img, null);
        w.addChild(nullAppSprite);
        int px = renderCenterPixel(w);
        if (px == 0xff000000) {
            nullSpriteRenderOk = 1;
        }

        // AnimationController weight suppression (weight=0) and 2-track weighted blend (0.25*10 + 0.75*30 = 25)
        Group node = new Group();
        node.setTranslation(99.0f, 0.0f, 0.0f);
        KeyframeSequence s0 = new KeyframeSequence(1, 3, KeyframeSequence.STEP);
        s0.setKeyframe(0, 0, new float[] { 10.0f, 0.0f, 0.0f });
        s0.setDuration(10);
        AnimationController c0 = new AnimationController();
        c0.setWeight(0.0f);
        AnimationTrack t0 = new AnimationTrack(s0, AnimationTrack.TRANSLATION);
        t0.setController(c0);
        node.addAnimationTrack(t0);
        node.animate(0);
        float[] tr = new float[3];
        node.getTranslation(tr);
        boolean zeroSkipped = Math.abs(tr[0] - 99.0f) < 1e-4f;

        KeyframeSequence s1 = new KeyframeSequence(1, 3, KeyframeSequence.STEP);
        s1.setKeyframe(0, 0, new float[] { 30.0f, 0.0f, 0.0f });
        s1.setDuration(10);
        AnimationController c1 = new AnimationController();
        c0.setWeight(0.25f);
        c1.setWeight(0.75f);
        AnimationTrack t1 = new AnimationTrack(s1, AnimationTrack.TRANSLATION);
        t1.setController(c1);
        node.addAnimationTrack(t1);
        node.animate(0);
        node.getTranslation(tr);
        boolean blendedOk = Math.abs(tr[0] - 25.0f) < 1e-3f;
        if (zeroSkipped && blendedOk) {
            animWeightBlendOk = 1;
        }
    }

    private static void testLoaderExternalRef() {
        try {
            Object3D[] roots = Loader.load("/sub/extref.m3g");
            if (roots != null && roots.length == 1 && roots[0] instanceof Texture2D) {
                Texture2D tex = (Texture2D) roots[0];
                if (tex.getImage() != null && tex.getImage().getWidth() == 1) {
                    loaderExtRefOk = 1;
                }
            }
        } catch (IOException ignored) {
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
