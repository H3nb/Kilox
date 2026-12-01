// SPDX-License-Identifier: GPL-3.0-only
package audio;

import com.nokia.mid.sound.Sound;
import com.nokia.mid.sound.SoundListener;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.lcdui.AlertType;
import javax.microedition.lcdui.Display;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.TimeBase;
import javax.microedition.media.control.ToneControl;
import javax.microedition.midlet.MIDlet;

public final class AudioEnhanceMidlet extends MIDlet implements SoundListener {
    static int nokiaFreqOk;
    static int nokiaStopEvents;
    static int nokiaOtaOk;
    static int nokiaAdpcmOk;
    static int toneControlOk;
    static int timeBaseOk;
    static int amrOk;
    static int mp3Ok;
    static int smfQuirkOk;
    static int alertSoundOk;
    static int supportedTypesCount;

    private Sound freqSound;
    private Player amrPlayer;
    private Player mp3Player;
    private Player midiPlayer;
    private Player tonePlayer;

    public void soundStateChanged(Sound sound, int event) {
        if (sound == freqSound && event == Sound.SOUND_STOPPED) {
            nokiaStopEvents++;
        }
    }

    private byte[] readAll(String path) throws IOException {
        InputStream in = getClass().getResourceAsStream(path);
        if (in == null) {
            return null;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[256];
        int n;
        while ((n = in.read(buf)) != -1) {
            out.write(buf, 0, n);
        }
        in.close();
        return out.toByteArray();
    }

    protected void startApp() {
        try {
            supportedTypesCount = Manager.getSupportedContentTypes(null).length;

            // 1. Nokia Sound (freq + duration) + SoundListener
            freqSound = new Sound(440, 200L);
            freqSound.setSoundListener(this);
            freqSound.setGain(200);
            freqSound.play(1);
            if (freqSound.getState() == Sound.SOUND_PLAYING && freqSound.getGain() == 200) {
                nokiaFreqOk = 1;
            }

            // 2. Nokia Sound (FORMAT_TONE OTA ringtone)
            byte[] ota = readAll("/audio/ring.ota");
            Sound otaSound = new Sound(ota, Sound.FORMAT_TONE);
            otaSound.play(1);
            if (otaSound.getState() == Sound.SOUND_PLAYING) {
                nokiaOtaOk = 1;
            }

            // 3. Nokia Sound (FORMAT_WAV with IMA ADPCM)
            byte[] adpcm = readAll("/audio/adpcm.wav");
            Sound adpcmSound = new Sound(adpcm, Sound.FORMAT_WAV);
            adpcmSound.play(1);
            if (adpcmSound.getState() == Sound.SOUND_PLAYING) {
                nokiaAdpcmOk = 1;
            }

            // 4. JSR-135 device://tone + ToneControl + TimeBase
            tonePlayer = Manager.createPlayer("device://tone");
            tonePlayer.realize();
            TimeBase tb = tonePlayer.getTimeBase();
            if (tb != null && tb.getTime() >= 0L) {
                timeBaseOk = 1;
            }
            ToneControl tc = (ToneControl) tonePlayer.getControl("ToneControl");
            if (tc != null) {
                byte[] seq = new byte[] {
                    ToneControl.VERSION, 1,
                    ToneControl.TEMPO, 30,
                    ToneControl.RESOLUTION, 16,
                    ToneControl.C4, 4,
                    ToneControl.SILENCE, 2,
                    69, 4
                };
                tc.setSequence(seq);
                tonePlayer.prefetch();
                tonePlayer.start();
                if (tonePlayer.getDuration() > 500000L && tonePlayer.getState() == Player.STARTED) {
                    toneControlOk = 1;
                }
            }

            // 5. AMR-NB via MMAPI
            amrPlayer = Manager.createPlayer("resource:/audio/voice.amr");
            amrPlayer.realize();
            amrPlayer.prefetch();
            amrPlayer.start();
            if ("audio/amr".equals(amrPlayer.getContentType()) && amrPlayer.getDuration() > 50000L) {
                amrOk = 1;
            }

            // 6. MP3 streaming via MMAPI
            mp3Player = Manager.createPlayer("resource:/audio/track.mp3");
            mp3Player.realize();
            mp3Player.prefetch();
            mp3Player.setLoopCount(-1);
            mp3Player.start();
            if ("audio/mpeg".equals(mp3Player.getContentType()) && mp3Player.getDuration() > 50000L) {
                mp3Ok = 1;
            }

            // 7. Malformed SMF format-0 with 2 tracks
            midiPlayer = Manager.createPlayer("resource:/audio/quirk.mid");
            midiPlayer.realize();
            midiPlayer.prefetch();
            midiPlayer.setLoopCount(-1);
            midiPlayer.start();
            if ("audio/midi".equals(midiPlayer.getContentType()) && midiPlayer.getDuration() >= 500000L) {
                smfQuirkOk = 1;
            }

            // 8. AlertType.playSound(Display)
            Display display = Display.getDisplay(this);
            if (AlertType.INFO.playSound(display)) {
                alertSoundOk = 1;
            }
        } catch (IOException ignored) {
        } catch (MediaException ignored) {
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
