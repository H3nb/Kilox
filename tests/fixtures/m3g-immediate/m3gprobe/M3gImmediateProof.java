// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import java.util.Hashtable;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;
import javax.microedition.m3g.Appearance;
import javax.microedition.m3g.Background;
import javax.microedition.m3g.Camera;
import javax.microedition.m3g.CompositingMode;
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.Image2D;
import javax.microedition.m3g.Light;
import javax.microedition.m3g.Material;
import javax.microedition.m3g.PolygonMode;
import javax.microedition.m3g.Texture2D;
import javax.microedition.m3g.Transform;
import javax.microedition.m3g.TriangleStripArray;
import javax.microedition.m3g.VertexArray;
import javax.microedition.m3g.VertexBuffer;

public class M3gImmediateProof extends MIDlet {
    public static Image rendered;
    public static Image clipped;
    public static Image afterSet;
    public static Image afterTarget;
    public static Image projectiveTexture;
    public static int viewportOk;
    public static int propsOk;
    public static int transformOk;
    public static int image2dTargetOk;

    public M3gImmediateProof() {}

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    protected void startApp() {
        Hashtable props = Graphics3D.getProperties();
        Integer maxLights = (Integer) props.get("maxLights");
        Integer texUnits = (Integer) props.get("numTextureUnits");
        Boolean persp = (Boolean) props.get("supportPerspectiveCorrection");
        if (maxLights != null && maxLights.intValue() == 8
            && texUnits != null && texUnits.intValue() == 2
            && persp != null && persp.booleanValue()) {
            propsOk = 42;
        }

        // Verify Transform translate + invert round-trip.
        Transform t = new Transform();
        t.postTranslate(2.0f, -3.0f, 4.0f);
        Transform inv = new Transform(t);
        inv.invert();
        float[] pt = new float[] { 5.0f, 1.0f, -2.0f, 1.0f };
        t.transform(pt);
        inv.transform(pt);
        if (Math.abs(pt[0] - 5.0f) < 1e-4f
            && Math.abs(pt[1] - 1.0f) < 1e-4f
            && Math.abs(pt[2] - (-2.0f)) < 1e-4f) {
            transformOk = 42;
        }

        // Render a lit + textured near quad and a far green quad onto a 64x64 LCDUI Image.
        rendered = Image.createImage(64, 64);
        Graphics g = rendered.getGraphics();
        Graphics3D g3d = Graphics3D.getInstance();
        g3d.bindTarget(g, true, 0);
        g3d.setViewport(0, 0, 64, 64);

        Background bg = new Background();
        bg.setColor(0xff102030);
        g3d.clear(bg);

        Camera cam = new Camera();
        cam.setPerspective(60.0f, 1.0f, 0.5f, 50.0f);
        g3d.setCamera(cam, null);

        g3d.resetLights();
        Light light = new Light();
        light.setMode(Light.DIRECTIONAL);
        light.setColor(0x00ffffff);
        light.setIntensity(1.0f);
        g3d.addLight(light, null);

        // Near quad at z = -2.0 (scaled from short coords)
        VertexArray nearPos = new VertexArray(4, 3, 2);
        nearPos.set(0, 4, new short[] {
            -1, -1, 0,
             1, -1, 0,
            -1,  1, 0,
             1,  1, 0
        });
        VertexArray nearNorm = new VertexArray(4, 3, 1);
        nearNorm.set(0, 4, new byte[] {
            0, 0, 127,
            0, 0, 127,
            0, 0, 127,
            0, 0, 127
        });
        VertexArray nearUv = new VertexArray(4, 2, 1);
        nearUv.set(0, 4, new byte[] {
            0, 1,
            1, 1,
            0, 0,
            1, 0
        });
        VertexBuffer nearVb = new VertexBuffer();
        nearVb.setPositions(nearPos, 0.5f, new float[] { 0.0f, 0.0f, -2.0f });
        nearVb.setNormals(nearNorm);
        nearVb.setTexCoords(0, nearUv, 1.0f, null);

        TriangleStripArray strip = new TriangleStripArray(0, new int[] { 4 });

        // 2x2 solid red RGB texture
        byte[] redTexPixels = new byte[] {
            (byte) 240, 20, 20,  (byte) 240, 20, 20,
            (byte) 240, 20, 20,  (byte) 240, 20, 20
        };
        Image2D texImg = new Image2D(Image2D.RGB, 2, 2);
        texImg.set(0, 0, 2, 2, redTexPixels);
        Texture2D tex = new Texture2D(texImg);
        tex.setBlending(Texture2D.FUNC_MODULATE);
        tex.setFiltering(Texture2D.FILTER_BASE_LEVEL, Texture2D.FILTER_NEAREST);

        Material mat = new Material();
        mat.setColor(Material.DIFFUSE, 0xffffffff);
        PolygonMode pm = new PolygonMode();
        pm.setCulling(PolygonMode.CULL_BACK);
        pm.setWinding(PolygonMode.WINDING_CCW);
        CompositingMode cm = new CompositingMode();
        cm.setDepthTestEnable(true);
        cm.setDepthWriteEnable(true);

        Appearance nearApp = new Appearance();
        nearApp.setTexture(0, tex);
        nearApp.setMaterial(mat);
        nearApp.setPolygonMode(pm);
        nearApp.setCompositingMode(cm);

        g3d.render(nearVb, strip, nearApp, null);

        // Far green quad at z = -4.0 (drawn second, must stay behind near red quad)
        VertexArray farPos = new VertexArray(4, 3, 2);
        farPos.set(0, 4, new short[] {
            -2, -2, 0,
             2, -2, 0,
            -2,  2, 0,
             2,  2, 0
        });
        VertexBuffer farVb = new VertexBuffer();
        farVb.setPositions(farPos, 1.0f, new float[] { 0.0f, 0.0f, -4.0f });
        farVb.setDefaultColor(0xff20c830);
        Appearance farApp = new Appearance();
        farApp.setPolygonMode(pm);
        farApp.setCompositingMode(cm);

        g3d.render(farVb, strip, farApp, null);
        g3d.releaseTarget();

        // Both mutation paths must refresh the same Texture2D with the same sampler.
        texImg.set(0, 0, 2, 2, new byte[] {
            20, (byte) 240, 20,  20, (byte) 240, 20,
            20, (byte) 240, 20,  20, (byte) 240, 20
        });
        afterSet = renderTexture(g3d, nearVb, strip, nearApp);
        g3d.bindTarget(texImg, false, 0);
        Background updated = new Background();
        updated.setColor(0xff1414f0);
        g3d.clear(updated);
        g3d.releaseTarget();
        afterTarget = renderTexture(g3d, nearVb, strip, nearApp);

        VertexArray coords3 = new VertexArray(4, 3, 1);
        coords3.set(0, 4, new byte[] { 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1 });
        nearVb.setTexCoords(0, coords3, 0.5f, new float[] { 0.8f, 0.0f, 0.5f });
        tex.setImage(new Image2D(Image2D.RGB, 2, 1, new byte[] { -1, 0, 0, 0, 0, -1 }));
        Transform projective = new Transform();
        projective.set(new float[] { 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1 });
        tex.setTransform(projective);
        projectiveTexture = renderTexture(g3d, nearVb, strip, nearApp);

        // Also test direct Image2D offscreen target clear + release.
        Image2D off = new Image2D(Image2D.RGB, 8, 8);
        g3d.bindTarget(off, false, Graphics3D.OVERWRITE);
        g3d.setViewport(0, 0, 8, 8);
        Background blueBg = new Background();
        blueBg.setColor(0xff0000ff);
        g3d.clear(blueBg);
        g3d.releaseTarget();
        if (g3d.getTarget() == null) {
            image2dTargetOk = 42;
        }

        // A fresh bind uses the Graphics clip in the coordinates at bind time.
        clipped = Image.createImage(32, 24);
        Graphics cg = clipped.getGraphics();
        cg.setColor(0x000044);
        cg.fillRect(0, 0, 32, 24);
        cg.translate(7, 5);
        cg.setClip(2, 3, 10, 8);
        g3d.bindTarget(cg);
        if (g3d.getViewportX() == 2 && g3d.getViewportY() == 3
            && g3d.getViewportWidth() == 10 && g3d.getViewportHeight() == 8) {
            viewportOk = 42;
        }
        // Changing the Graphics origin after binding must not move 3D output.
        cg.translate(4, 4);
        bg.setColor(0xff005500);
        g3d.clear(bg);
        g3d.setViewport(4, 5, 2, 2);
        bg.setColor(0xff660000);
        g3d.clear(bg);
        g3d.releaseTarget();

    }

    private static Image renderTexture(Graphics3D g3d, VertexBuffer vertices,
                                       TriangleStripArray faces, Appearance appearance) {
        Image target = Image.createImage(64, 64);
        g3d.bindTarget(target.getGraphics());
        g3d.clear(null);
        g3d.render(vertices, faces, appearance, null);
        g3d.releaseTarget();
        return target;
    }
}
