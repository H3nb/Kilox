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

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
