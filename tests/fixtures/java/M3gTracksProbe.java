// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.m3g.*;
import javax.microedition.midlet.MIDlet;

public final class M3gTracksProbe extends MIDlet {
    static int validationOk;

    private static AnimationTrack track(int property, int size) {
        return new AnimationTrack(new KeyframeSequence(2, size, KeyframeSequence.LINEAR), property);
    }

    protected void startApp() {
        Light light = new Light();
        try { track(AnimationTrack.TRANSLATION, 1); return; }
        catch (IllegalArgumentException expected) {}
        try { light.addAnimationTrack(track(AnimationTrack.SHININESS, 1)); return; }
        catch (IllegalArgumentException expected) {}
        AnimationTrack first = track(AnimationTrack.SCALE, 1);
        light.addAnimationTrack(first);
        try { light.addAnimationTrack(first); return; }
        catch (IllegalArgumentException expected) {}
        AnimationTrack xyz = track(AnimationTrack.SCALE, 3);
        try { light.addAnimationTrack(xyz); return; }
        catch (IllegalArgumentException expected) {}
        light.addAnimationTrack(track(AnimationTrack.SCALE, 1));
        new Light().addAnimationTrack(xyz);
        if (light.getAnimationTrackCount() == 2 && light.getAnimationTrack(0) == first) validationOk = 1;
        interval();
        colors();
        lighting();
        crop();
        spline();
        squad();
        checksum();
        palette();
        notifyDestroyed();
    }

    static int intervalOk;
    private static void interval() {
        Group root = new Group();
        Image2D image = new Image2D(Image2D.RGB, 2, 2);
        Appearance shared = new Appearance();
        Sprite3D child = new Sprite3D(false, image, shared);
        root.addChild(child);
        root.addChild(new Sprite3D(false, image, shared));
        if (root.animate(0) != Integer.MAX_VALUE) return;
        AnimationTrack a = track(AnimationTrack.ALPHA, 1);
        KeyframeSequence s = a.getKeyframeSequence();
        s.setKeyframe(0, 0, new float[] {0});
        s.setKeyframe(1, 100, new float[] {1});
        s.setDuration(100);
        AnimationController ctrl = new AnimationController();
        ctrl.setActiveInterval(25, 75);
        a.setController(ctrl);
        child.addAnimationTrack(a);
        if (root.animate(10) != 15 || child.getAlphaFactor() != 1) return;
        if (root.animate(25) != 0 || child.getAlphaFactor() != 0.25f) return;
        if (root.animate(50) != 0 || child.getAlphaFactor() != 0.5f) return;
        if (root.animate(75) != Integer.MAX_VALUE || child.getAlphaFactor() != 0.5f) return;
        intervalOk = 1;
    }

    private static void attach(Object3D target, int property, float... values) {
        AnimationTrack a = track(property, values.length);
        KeyframeSequence s = a.getKeyframeSequence();
        s.setDuration(100);
        s.setKeyframe(0, 0, values);
        s.setKeyframe(1, 100, values);
        a.setController(new AnimationController());
        target.addAnimationTrack(a);
    }

    static int colorsOk;
    private static void colors() {
        Material m = new Material();
        attach(m, AnimationTrack.ALPHA, 0.5f);
        attach(m, AnimationTrack.DIFFUSE_COLOR, -1, 0.5f, 2);
        attach(m, AnimationTrack.AMBIENT_COLOR, 1, 0, 0);
        attach(m, AnimationTrack.EMISSIVE_COLOR, 0, 1, 0);
        attach(m, AnimationTrack.SPECULAR_COLOR, 0, 0, 1);
        attach(m, AnimationTrack.SHININESS, 150);
        m.animate(0);
        if (m.getColor(Material.DIFFUSE) != 0x800080ff || m.getShininess() != 128
                || m.getColor(Material.AMBIENT) != 0xff0000 || m.getColor(Material.EMISSIVE) != 0xff00
                || m.getColor(Material.SPECULAR) != 255) return;
        Background bg = new Background();
        VertexBuffer vb = new VertexBuffer();
        Light light = new Light();
        Fog fog = new Fog();
        Texture2D tex = new Texture2D(new Image2D(Image2D.RGB, 2, 2));
        Object3D[] targets = {bg, vb, light, fog, tex};
        for (int i = 0; i < targets.length; i++) {
            attach(targets[i], AnimationTrack.COLOR, 1, 0, 1);
            if (i < 2) attach(targets[i], AnimationTrack.ALPHA, i == 0 ? 1 : 0);
            targets[i].animate(0);
        }
        if (bg.getColor() != 0xffff00ff || vb.getDefaultColor() != 0xff00ff
                || light.getColor() != 0xff00ff || fog.getColor() != 0xff00ff
                || tex.getBlendColor() != 0xff00ff) return;
        javax.microedition.lcdui.Image img = javax.microedition.lcdui.Image.createImage(2, 2);
        Graphics3D g = Graphics3D.getInstance();
        g.bindTarget(img.getGraphics());
        g.clear(bg);
        g.releaseTarget();
        int[] rgb = new int[1];
        img.getRGB(rgb, 0, 1, 0, 0, 1, 1);
        if (rgb[0] != 0xffff00ff) return;
        colorsOk = 1;
    }

    static int lightingOk;
    private static void lighting() {
        Light l = new Light();
        AnimationTrack intensity = track(AnimationTrack.INTENSITY, 1);
        KeyframeSequence s = intensity.getKeyframeSequence();
        s.setDuration(100);
        s.setKeyframe(0, 0, new float[] {0});
        s.setKeyframe(1, 100, new float[] {1});
        intensity.setController(new AnimationController());
        l.addAnimationTrack(intensity);
        attach(l, AnimationTrack.SPOT_ANGLE, 100);
        attach(l, AnimationTrack.SPOT_EXPONENT, 150);
        l.animate(25);
        if (l.getIntensity() != 0.25f || l.getSpotAngle() != 90 || l.getSpotExponent() != 128) return;
        Fog f = new Fog();
        attach(f, AnimationTrack.DENSITY, -1);
        attach(f, AnimationTrack.NEAR_DISTANCE, -5);
        attach(f, AnimationTrack.FAR_DISTANCE, -2);
        f.animate(0);
        if (f.getDensity() != 0 || f.getNearDistance() != -5 || f.getFarDistance() != -2) return;
        Camera c = new Camera();
        attach(c, AnimationTrack.FIELD_OF_VIEW, 200);
        attach(c, AnimationTrack.NEAR_DISTANCE, -2);
        attach(c, AnimationTrack.FAR_DISTANCE, 4);
        float[] p = new float[4];
        c.setPerspective(60, 1, 1, 2);
        c.animate(0);
        c.getProjection(p);
        if (p[0] >= 180 || p[0] < 179 || p[2] != Float.MIN_VALUE || p[3] != 4) return;
        c.setParallel(60, 1, 1, 2);
        c.animate(0);
        c.getProjection(p);
        if (p[0] != 200 || p[2] != -2 || p[3] != 4) return;
        lightingOk = 1;
    }

    static int cropOk;
    private static void crop() {
        Background bg = new Background();
        bg.setCrop(0, 0, 5, 6);
        attach(bg, AnimationTrack.CROP, 2, -3);
        bg.animate(0);
        if (bg.getCropX() != 2 || bg.getCropY() != -3 || bg.getCropWidth() != 5 || bg.getCropHeight() != 6) return;
        Background clipped = new Background();
        attach(clipped, AnimationTrack.CROP, 0, 0, -4, 7);
        clipped.animate(0);
        if (clipped.getCropWidth() != 0 || clipped.getCropHeight() != 7) return;
        Image2D image = new Image2D(Image2D.RGB, 2, 2, new byte[] {-1, 0, 0, 0, -1, 0, -1, 0, 0, 0, -1, 0});
        Sprite3D sprite = new Sprite3D(false, image, new Appearance());
        attach(sprite, AnimationTrack.CROP, 0, 0, -2, 2);
        sprite.animate(0);
        if (sprite.getCropWidth() != -2 || sprite.getCropHeight() != 2) return;
        javax.microedition.lcdui.Image dst = javax.microedition.lcdui.Image.createImage(2, 2);
        Graphics3D g = Graphics3D.getInstance();
        g.bindTarget(dst.getGraphics());
        Camera camera = new Camera();
        camera.setParallel(2, 1, -1, 1);
        g.setCamera(camera, null);
        g.clear(null);
        g.render(sprite, null);
        g.releaseTarget();
        int[] pixels = new int[2];
        dst.getRGB(pixels, 0, 2, 0, 0, 2, 1);
        if (pixels[0] != 0xff00ff00 || pixels[1] != 0xffff0000) return;
        Sprite3D large = new Sprite3D(false, image, new Appearance());
        attach(large, AnimationTrack.CROP, 0, 0, -5000, 5000);
        large.animate(0);
        if (large.getCropWidth() != -1024 || large.getCropHeight() != 1024) return;
        cropOk = 1;
    }

    static int splineOk;
    private static void spline() {
        KeyframeSequence s = new KeyframeSequence(3, 1, KeyframeSequence.SPLINE);
        s.setDuration(40);
        s.setKeyframe(0, 0, new float[] {0});
        s.setKeyframe(1, 10, new float[] {3});
        s.setKeyframe(2, 30, new float[] {6});
        AnimationTrack a = new AnimationTrack(s, AnimationTrack.INTENSITY);
        a.setController(new AnimationController());
        Light l = new Light();
        l.addAnimationTrack(a);
        // Hermite midpoint = average + (start tangent - end tangent) / 8.
        l.animate(5);
        if (l.getIntensity() != 1.25f) return;
        l.animate(20);
        if (l.getIntensity() != 5) return;
        s.setRepeatMode(KeyframeSequence.LOOP);
        l.animate(35);
        if (l.getIntensity() != 3.0625f) return;
        l.animate(-5);
        if (l.getIntensity() != 3.0625f) return;
        splineOk = 1;
    }

    static int squadOk;
    private static void squad() {
        KeyframeSequence s = new KeyframeSequence(2, 4, KeyframeSequence.SQUAD);
        s.setDuration(100);
        s.setKeyframe(0, 0, new float[] {0, 0, 0, 2});
        s.setKeyframe(1, 100, new float[] {0, 0, -1, -1});
        AnimationTrack a = new AnimationTrack(s, AnimationTrack.ORIENTATION);
        a.setController(new AnimationController());
        Light light = new Light();
        light.addAnimationTrack(a);
        float[] axis = new float[4];
        s.getKeyframe(1, axis);
        if (Math.abs(axis[2] + 0.70710678f) > 0.00001f) return;
        // With zero endpoint tangents, a single-axis rotation follows 90 * (3t^2 - 2t^3).
        light.animate(25);
        light.getOrientation(axis);
        if (Math.abs(axis[0] - 14.0625f) > 0.01f || axis[3] < 0.999f) return;
        s.setKeyframe(1, 100, new float[] {0, 0, 1, 1});
        light.animate(25);
        light.getOrientation(axis);
        if (Math.abs(axis[0] - 14.0625f) > 0.01f) return;
        light.animate(100);
        light.getOrientation(axis);
        if (Math.abs(axis[0] - 90) > 0.01f) return;
        squadOk = 1;
    }

    static int checksumOk;
    private static void checksum() {
        // Plain header ending at byte 41, then a zlib section with one empty Group.
        byte[] file = {
            -85, 74, 83, 82, 49, 56, 52, -69, 13, 10, 26, 10, 0, 30,
            0, 0, 0, 17, 0, 0, 0, 0, 12, 0, 0, 0, 1, 0,
            0, 78, 0, 0, 0, 78, 0, 0, 0, 0, -39, 0, 125, 9,
            1, 36, 0, 0, 0, 31, 0, 0, 0, 120, -100, -29, -108, 98,
            96, 96, 96, 103, 64, 6, -116, -116, -1, 65, 0, -52, 1, 0,
            44, -25, 5, 40, 100, 9, -127, -124
        };
        try {
            if (Loader.load(file, 0)[0].getUserID() != 7) return;
        } catch (java.io.IOException unexpected) { return; }
        file[41] ^= 1;
        try { Loader.load(file, 0); return; }
        catch (java.io.IOException expected) {}
        file[41] ^= 1;
        file[file.length - 1] ^= 1;
        try { Loader.load(file, 0); return; }
        catch (java.io.IOException expected) {}
        checksumOk = 1;
    }

    static int paletteOk;
    private static void palette() {
        byte[] indices = {(byte) 255};
        byte[] palette = new byte[769];
        palette[765] = -1;
        palette[768] = 42;
        Image2D img = new Image2D(Image2D.RGB, 1, 1, indices, palette);
        Background bg = new Background();
        bg.setImage(img);
        javax.microedition.lcdui.Image dst = javax.microedition.lcdui.Image.createImage(1, 1);
        Graphics3D g = Graphics3D.getInstance();
        g.bindTarget(dst.getGraphics());
        g.clear(bg);
        g.releaseTarget();
        int[] pixel = new int[1];
        dst.getRGB(pixel, 0, 1, 0, 0, 1, 1);
        if (pixel[0] != 0xffff0000) return;
        new Image2D(Image2D.RGB, 1, 1, indices, new byte[0]);
        try { new Image2D(Image2D.RGB, 1, 1, indices, new byte[767]); return; }
        catch (IllegalArgumentException expected) {}
        try { new Image2D(Image2D.RGB, 65536, 65536, indices, palette); return; }
        catch (IllegalArgumentException expected) {}
        paletteOk = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
