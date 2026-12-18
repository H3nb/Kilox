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
        notifyDestroyed();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
