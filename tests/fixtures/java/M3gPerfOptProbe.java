// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.m3g.*;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room JSR-184 M3G 1.1 regression probe for M3G zero-alloc / fast-path optimizations:
 * - Transform.postMultiply(self) aliasing, invert() atomicity, postRotate & postRotateQuat accuracy
 * - Node.getTransformTo for self, 1-hop/multi-hop descendant, cousin, ancestor, and disconnected nodes
 * - Transformable ORIENTATION quaternion animation (positive/negative qw, small angle, 180 deg)
 * - SkinnedMesh multi-entry same-bone evaluation, animated orientation normals, and duplicate() cache isolation
 */
public final class M3gPerfOptProbe extends MIDlet {
    static int transformOk;
    static int nodeTransformOk;
    static int orientAnimOk;
    static int skinnedMultiEntryOk;
    static int skinnedDuplicateOk;
    static int nodeAlignOk;
    static int allOk;

    private static boolean approxEq(float a, float b, float eps) {
        return Math.abs(a - b) <= eps;
    }

    private static boolean matrixApproxEq(Transform a, Transform b, float eps) {
        float[] ma = new float[16];
        float[] mb = new float[16];
        a.get(ma);
        b.get(mb);
        for (int i = 0; i < 16; i++) {
            if (!approxEq(ma[i], mb[i], eps)) {
                return false;
            }
        }
        return true;
    }

    private static boolean isIdentity(Transform t, float eps) {
        float[] m = new float[16];
        t.get(m);
        for (int r = 0; r < 4; r++) {
            for (int c = 0; c < 4; c++) {
                float expected = (r == c) ? 1.0f : 0.0f;
                if (!approxEq(m[r * 4 + c], expected, eps)) {
                    return false;
                }
            }
        }
        return true;
    }

    protected void startApp() {
        testTransform();
        testNodeGetTransformTo();
        testOrientationAnimation();
        testSkinnedMesh();
        testNodeAlign();
        if (transformOk == 1
            && nodeTransformOk == 1
            && orientAnimOk == 1
            && skinnedMultiEntryOk == 1
            && skinnedDuplicateOk == 1
            && nodeAlignOk == 1) {
            allOk = 42;
        }
        notifyDestroyed();
    }

    private static void testTransform() {
        // 1) postMultiply(self) aliasing safety
        Transform a = new Transform();
        a.postTranslate(2.0f, -3.0f, 5.0f);
        a.postRotate(37.0f, 1.0f, 2.0f, 3.0f);
        a.postScale(1.5f, 0.75f, 2.0f);
        Transform ref = new Transform(a);
        Transform copy = new Transform(a);
        ref.postMultiply(copy);
        a.postMultiply(a);
        boolean aliasOk = matrixApproxEq(a, ref, 1e-5f);

        // 2) invert() accuracy
        Transform inv = new Transform(copy);
        inv.invert();
        Transform prod = new Transform(copy);
        prod.postMultiply(inv);
        boolean invOk = isIdentity(prod, 1e-4f);

        // 3) invert() atomicity on singular matrix
        float[] singularData = new float[] {
            1.0f, 2.0f, 3.0f, 4.0f,
            5.0f, 6.0f, 7.0f, 8.0f,
            0.0f, 0.0f, 0.0f, 0.0f,
            9.0f, 10.0f, 11.0f, 12.0f
        };
        Transform singular = new Transform();
        singular.set(singularData);
        boolean threwArith = false;
        try {
            singular.invert();
        } catch (ArithmeticException expected) {
            threwArith = true;
        }
        float[] afterSingular = new float[16];
        singular.get(afterSingular);
        boolean atomicOk = threwArith;
        for (int i = 0; i < 16; i++) {
            if (afterSingular[i] != singularData[i]) {
                atomicOk = false;
            }
        }

        // 4) postRotate vs postRotateQuat numerical accuracy (including non-trivial base matrix)
        Transform r1 = new Transform();
        r1.postTranslate(3.0f, -4.0f, 7.0f);
        r1.postScale(2.0f, 3.0f, 0.5f);
        Transform r2 = new Transform(r1);
        double halfRad = Math.toRadians(37.0) * 0.5;
        double s = Math.sin(halfRad);
        double c = Math.cos(halfRad);
        double axisLen = Math.sqrt(1.0 + 4.0 + 9.0);
        r1.postRotate(37.0f, 1.0f, 2.0f, 3.0f);
        r2.postRotateQuat(
            (float) (1.0 / axisLen * s),
            (float) (2.0 / axisLen * s),
            (float) (3.0 / axisLen * s),
            (float) c
        );
        float[] m1 = new float[16];
        r1.get(m1);
        boolean rotOk = matrixApproxEq(r1, r2, 1e-5f)
            && approxEq(m1[3], 3.0f, 1e-5f)
            && approxEq(m1[7], -4.0f, 1e-5f)
            && approxEq(m1[11], 7.0f, 1e-5f);

        if (aliasOk && invOk && atomicOk && rotOk) {
            transformOk = 1;
        }
    }

    private static void testNodeGetTransformTo() {
        Group root = new Group();
        Group branchA = new Group();
        Group leafA = new Group();
        Group branchB = new Group();
        Group leafB = new Group();
        Group otherRoot = new Group();

        branchA.setTranslation(2.0f, 0.0f, 0.0f);
        branchA.setOrientation(90.0f, 0.0f, 0.0f, 1.0f);
        leafA.setTranslation(0.0f, 3.0f, 0.0f);

        branchB.setTranslation(-1.0f, 4.0f, 2.0f);
        branchB.setOrientation(45.0f, 0.0f, 1.0f, 0.0f);
        leafB.setTranslation(1.0f, -2.0f, 0.5f);

        root.addChild(branchA);
        branchA.addChild(leafA);
        root.addChild(branchB);
        branchB.addChild(leafB);

        // Self
        Transform t = new Transform();
        t.postTranslate(9.0f, 9.0f, 9.0f);
        boolean selfOk = leafA.getTransformTo(leafA, t) && isIdentity(t, 1e-5f);

        // 1-hop descendant
        Transform oneHop = new Transform();
        Transform compA = new Transform();
        branchA.getCompositeTransform(compA);
        boolean oneHopOk = branchA.getTransformTo(root, oneHop) && matrixApproxEq(oneHop, compA, 1e-5f);

        // Multi-hop descendant
        Transform multiHop = new Transform();
        Transform expectedMulti = new Transform(compA);
        Transform compLeafA = new Transform();
        leafA.getCompositeTransform(compLeafA);
        expectedMulti.postMultiply(compLeafA);
        boolean multiHopOk = leafA.getTransformTo(root, multiHop) && matrixApproxEq(multiHop, expectedMulti, 1e-5f);

        // Cousin (leafA -> leafB): leafB_to_root * (leafA -> leafB) == leafA_to_root
        Transform aToB = new Transform();
        Transform bToRoot = new Transform();
        boolean cousinCall = leafA.getTransformTo(leafB, aToB) && leafB.getTransformTo(root, bToRoot);
        Transform checkCousin = new Transform(bToRoot);
        checkCousin.postMultiply(aToB);
        boolean cousinOk = cousinCall && matrixApproxEq(checkCousin, multiHop, 1e-4f);

        // Ancestor -> descendant (root -> leafA): (leafA -> root) * (root -> leafA) == I
        Transform rootToLeaf = new Transform();
        boolean ancCall = root.getTransformTo(leafA, rootToLeaf);
        Transform checkAnc = new Transform(multiHop);
        checkAnc.postMultiply(rootToLeaf);
        boolean ancOk = ancCall && isIdentity(checkAnc, 1e-4f);

        // Disconnected: returns false and leaves output unmodified
        Transform sentinel = new Transform();
        sentinel.postTranslate(7.0f, 8.0f, 9.0f);
        Transform beforeDisconn = new Transform(sentinel);
        boolean disconnOk = !leafA.getTransformTo(otherRoot, sentinel)
            && matrixApproxEq(sentinel, beforeDisconn, 0.0f);

        if (selfOk && oneHopOk && multiHopOk && cousinOk && ancOk && disconnOk) {
            nodeTransformOk = 1;
        }
    }

    private static boolean checkQuatAnim(float qx, float qy, float qz, float qw, float expectedDeg) {
        Group g = new Group();
        KeyframeSequence seq = new KeyframeSequence(1, 4, KeyframeSequence.SLERP);
        seq.setKeyframe(0, 0, new float[] { qx, qy, qz, qw });
        seq.setDuration(10);
        AnimationController ctrl = new AnimationController();
        AnimationTrack track = new AnimationTrack(seq, AnimationTrack.ORIENTATION);
        track.setController(ctrl);
        g.addAnimationTrack(track);
        g.animate(0);

        float[] aa = new float[4];
        g.getOrientation(aa);
        if (aa[0] < -1e-3f || aa[0] > 180.001f || !approxEq(aa[0], expectedDeg, 0.05f)) {
            return false;
        }
        Transform fromAnim = new Transform();
        g.getCompositeTransform(fromAnim);
        Transform fromQuat = new Transform();
        fromQuat.postRotateQuat(qx, qy, qz, qw);
        return matrixApproxEq(fromAnim, fromQuat, 1e-3f);
    }

    private static void testOrientationAnimation() {
        float s45 = (float) Math.sin(Math.toRadians(45.0));
        float c45 = (float) Math.cos(Math.toRadians(45.0));
        float s1 = (float) Math.sin(Math.toRadians(1.0));
        float c1 = (float) Math.cos(Math.toRadians(1.0));

        boolean posW = checkQuatAnim(0.0f, s45, 0.0f, c45, 90.0f);
        boolean negW = checkQuatAnim(0.0f, -s45, 0.0f, -c45, 90.0f);
        boolean smallAngle = checkQuatAnim(s1, 0.0f, 0.0f, c1, 2.0f);
        boolean halfTurn = checkQuatAnim(0.0f, 0.0f, 1.0f, 0.0f, 180.0f);

        if (posW && negW && smallAngle && halfTurn) {
            orientAnimOk = 1;
        }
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

    private static World makeLitWorld() {
        World w = new World();
        Camera cam = new Camera();
        cam.setParallel(4.0f, 1.0f, 0.1f, 20.0f);
        cam.setTranslation(0.0f, 0.0f, 5.0f);
        w.addChild(cam);
        w.setActiveCamera(cam);
        Background bg = new Background();
        bg.setColor(0xff000000);
        w.setBackground(bg);
        Light dir = new Light();
        dir.setMode(Light.DIRECTIONAL);
        dir.setColor(0xffffff);
        dir.setIntensity(1.0f);
        w.addChild(dir);
        return w;
    }

    private static void testSkinnedMesh() {
        byte[] pos = { -2, -2, 0,  2, -2, 0,  -2, 2, 0,  2, 2, 0 };
        byte[] norm = { 0, 0, 127,  0, 0, 127,  0, 0, 127,  0, 0, 127 };
        VertexBuffer vb = new VertexBuffer();
        VertexArray vaPos = new VertexArray(4, 3, 1);
        vaPos.set(0, 4, pos);
        vb.setPositions(vaPos, 1.0f, null);
        VertexArray vaNorm = new VertexArray(4, 3, 1);
        vaNorm.set(0, 4, norm);
        vb.setNormals(vaNorm);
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
        Group bone = new Group();
        skel.addChild(bone);
        SkinnedMesh sm = new SkinnedMesh(vb, ib, app, skel);
        // Multiple addTransform entries on the same bone covering disjoint ranges [0..2) and [2..4).
        sm.addTransform(bone, 2, 0, 2);
        sm.addTransform(bone, 2, 2, 2);

        // Animate bone orientation to 60 deg around Y via quaternion AnimationTrack.
        float s30 = (float) Math.sin(Math.toRadians(30.0));
        float c30 = (float) Math.cos(Math.toRadians(30.0));
        KeyframeSequence seq = new KeyframeSequence(1, 4, KeyframeSequence.SLERP);
        seq.setKeyframe(0, 0, new float[] { 0.0f, s30, 0.0f, c30 });
        seq.setDuration(10);
        AnimationController ctrl = new AnimationController();
        AnimationTrack track = new AnimationTrack(seq, AnimationTrack.ORIENTATION);
        track.setController(ctrl);
        bone.addAnimationTrack(track);

        World w1 = makeLitWorld();
        w1.addChild(sm);
        int pxRest = renderCenterPixel(w1) & 0xff;
        sm.animate(0);
        int pxAnim = renderCenterPixel(w1) & 0xff;
        if (pxRest >= 245 && pxAnim >= 115 && pxAnim <= 145) {
            skinnedMultiEntryOk = 1;
        }

        // Duplicate SkinnedMesh and verify cached output VertexBuffer/VertexArray are not aliased.
        SkinnedMesh dup = (SkinnedMesh) sm.duplicate();
        Node dupBone = dup.getSkeleton().getChild(0);
        bone.setTranslation(20.0f, 0.0f, 0.0f); // move original out of view
        dupBone.setOrientation(0.0f, 0.0f, 1.0f, 0.0f); // keep duplicate centered facing camera

        World w2 = makeLitWorld();
        w2.addChild(dup);

        int origPx1 = renderCenterPixel(w1) & 0xff;
        int dupPx = renderCenterPixel(w2) & 0xff;
        int origPx2 = renderCenterPixel(w1) & 0xff;
        if (origPx1 == 0 && dupPx >= 245 && origPx2 == 0) {
            skinnedDuplicateOk = 1;
        }
    }

    private static void testNodeAlign() {
        // 1) 2-axis billboard alignment via World.align(cam) with null zRef/yRef.
        World w = new World();
        Camera cam = new Camera();
        cam.setParallel(4.0f, 1.0f, 0.1f, 20.0f);
        cam.setTranslation(0.0f, 3.0f, 5.0f);
        w.addChild(cam);
        w.setActiveCamera(cam);

        Group billboard = new Group();
        billboard.setAlignment(null, Node.ORIGIN, null, Node.Y_AXIS);
        w.addChild(billboard);
        w.align(cam);

        Transform bt = new Transform();
        billboard.getCompositeTransform(bt);
        float[] bm = new float[16];
        bt.get(bm);
        double invLen = 1.0 / Math.sqrt(3.0 * 3.0 + 5.0 * 5.0);
        boolean twoAxisOk = approxEq(bm[2], 0.0f, 1e-4f)
            && approxEq(bm[6], (float) (3.0 * invLen), 1e-4f)
            && approxEq(bm[10], (float) (5.0 * invLen), 1e-4f)
            && approxEq(bm[0], 1.0f, 1e-4f);

        // 2) Single-axis Z-only alignment (90 deg and 180 deg anti-parallel).
        Group refRot = new Group();
        refRot.setOrientation(90.0f, 0.0f, 1.0f, 0.0f); // +Z becomes (+1, 0, 0)
        w.addChild(refRot);
        Group zOnly = new Group();
        zOnly.setAlignment(refRot, Node.Z_AXIS, null, Node.NONE);
        w.addChild(zOnly);
        zOnly.align(null);
        Transform zt = new Transform();
        zOnly.getCompositeTransform(zt);
        float[] zm = new float[16];
        zt.get(zm);
        boolean z90Ok = approxEq(zm[2], 1.0f, 1e-4f)
            && approxEq(zm[6], 0.0f, 1e-4f)
            && approxEq(zm[10], 0.0f, 1e-4f);

        refRot.setOrientation(-90.0f, 0.0f, 1.0f, 0.0f); // +Z becomes (-1, 0, 0) -> 180 deg from current (+1, 0, 0)
        zOnly.align(null);
        zOnly.getCompositeTransform(zt);
        zt.get(zm);
        boolean z180Ok = approxEq(zm[2], -1.0f, 1e-4f)
            && approxEq(zm[6], 0.0f, 1e-4f)
            && approxEq(zm[10], 0.0f, 1e-4f);

        // 3) Single-axis Y-only alignment.
        Group yRef = new Group();
        yRef.setOrientation(90.0f, 1.0f, 0.0f, 0.0f); // +Y becomes (0, 0, +1)
        w.addChild(yRef);
        Group yOnly = new Group();
        yOnly.setAlignment(null, Node.NONE, yRef, Node.Y_AXIS);
        w.addChild(yOnly);
        yOnly.align(null);
        Transform yt = new Transform();
        yOnly.getCompositeTransform(yt);
        float[] ym = new float[16];
        yt.get(ym);
        boolean yOnlyOk = approxEq(ym[1], 0.0f, 1e-4f)
            && approxEq(ym[5], 0.0f, 1e-4f)
            && approxEq(ym[9], 1.0f, 1e-4f);

        // 4) Error contracts: same target on null/null, disconnected reference arg, disconnected stored ref.
        Group outsider = new Group();
        boolean dupNullTargetErr = false;
        try {
            yOnly.setAlignment(null, Node.ORIGIN, null, Node.ORIGIN);
        } catch (IllegalArgumentException expected) {
            dupNullTargetErr = true;
        }
        boolean disconnArgErr = false;
        try {
            w.align(outsider);
        } catch (IllegalArgumentException expected) {
            disconnArgErr = true;
        }
        Group badNode = new Group();
        w.addChild(badNode);
        badNode.setAlignment(outsider, Node.ORIGIN, null, Node.NONE);
        boolean disconnRefErr = false;
        try {
            badNode.align(null);
        } catch (IllegalStateException expected) {
            disconnRefErr = true;
        }

        if (twoAxisOk && z90Ok && z180Ok && yOnlyOk && dupNullTargetErr && disconnArgErr && disconnRefErr) {
            nodeAlignOk = 1;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
