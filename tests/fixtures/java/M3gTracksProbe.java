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

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
