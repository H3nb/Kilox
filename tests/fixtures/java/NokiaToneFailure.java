// SPDX-License-Identifier: GPL-3.0-only
package audio;

import com.nokia.mid.sound.Sound;
import com.nokia.mid.sound.SoundListener;
import javax.microedition.midlet.MIDlet;

public final class NokiaToneFailure extends MIDlet implements SoundListener {
    static int events;
    static int rejected;
    static int immediate;
    static int stage;

    public void soundStateChanged(Sound sound, int event) {
        events = events * 10 + event;
    }

    private boolean rejectsPlay(Sound sound, int loop) {
        try {
            sound.play(loop);
            return false;
        } catch (IllegalArgumentException expected) {
            rejected++;
            return sound.getState() == Sound.SOUND_STOPPED;
        }
    }

    protected void startApp() {
        // Temporary OTA song with one quarter-note A, or two declared notes but only one present.
        byte[] valid = {2, 74, 58, -128, 64, 0, 38, -112, 0};
        byte[] broken = {2, 74, 58, -128, 64, 0, 70, -112};
        Sound sound = new Sound(broken, Sound.FORMAT_TONE);
        sound.setSoundListener(this);
        if (sound.getState() != Sound.SOUND_STOPPED || !rejectsPlay(sound, 1)
                || !rejectsPlay(sound, 0)) return;
        sound.resume();
        sound.stop();
        if (events != 0) return;
        sound.release();
        sound.play(1);
        if (sound.getState() != Sound.SOUND_UNINITIALIZED || events != 3) return;

        try { sound.init(null, Sound.FORMAT_TONE); }
        catch (NullPointerException expected) { immediate++; }
        try { sound.init(broken, 99); }
        catch (IllegalArgumentException expected) { immediate++; }
        try { sound.init(broken, Sound.FORMAT_WAV); }
        catch (IllegalArgumentException expected) { immediate++; }
        try { sound.init(new byte[4194305], Sound.FORMAT_TONE); }
        catch (IllegalArgumentException expected) { immediate++; }
        if (sound.getState() != Sound.SOUND_UNINITIALIZED || events != 3) return;

        sound.init(valid, Sound.FORMAT_TONE);
        if (!rejectsPlay(sound, -1)) return;
        sound.play(1);
        if (sound.getState() != Sound.SOUND_PLAYING || events != 310) return;
        sound.init(broken, Sound.FORMAT_TONE);
        sound.resume();
        if (!rejectsPlay(sound, 1) || events != 310131) return;
        stage = 1;
        sound.init(valid, Sound.FORMAT_TONE);
        sound.play(1);
        if (sound.getState() == Sound.SOUND_PLAYING) stage = 2;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
