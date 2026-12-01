// SPDX-License-Identifier: GPL-3.0-only
package audio;

import com.nokia.mid.sound.Sound;
import com.nokia.mid.sound.SoundListener;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.lcdui.AlertType;
import javax.microedition.lcdui.Display;
import javax.microedition.media.Control;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.TimeBase;
import javax.microedition.media.control.MIDIControl;
import javax.microedition.media.control.PitchControl;
import javax.microedition.media.control.RateControl;
import javax.microedition.media.control.TempoControl;
import javax.microedition.media.control.ToneControl;
import javax.microedition.media.protocol.ContentDescriptor;
import javax.microedition.media.protocol.DataSource;
import javax.microedition.media.protocol.SourceStream;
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
    static int tempoRatePitchOk;
    static int midiControlOk;
    static int dataSourceOk;

    private Sound freqSound;
    private Player amrPlayer;
    private Player mp3Player;
    private Player midiPlayer;
    private Player tonePlayer;
    private Player midiDevicePlayer;
    private Player dataSourcePlayer;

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

            // 5. AMR-NB via MMAPI + RateControl
            amrPlayer = Manager.createPlayer("resource:/audio/voice.amr");
            amrPlayer.realize();
            RateControl amrRate = (RateControl) amrPlayer.getControl("RateControl");
            amrPlayer.prefetch();
            amrPlayer.start();
            if ("audio/amr".equals(amrPlayer.getContentType())
                    && amrPlayer.getDuration() > 50000L
                    && amrRate != null
                    && amrRate.getRate() == 100000) {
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

            // 7. Malformed SMF format-0 with 2 tracks + TempoControl + RateControl + PitchControl
            midiPlayer = Manager.createPlayer("resource:/audio/quirk.mid");
            midiPlayer.realize();
            TempoControl tempo = (TempoControl) midiPlayer.getControl("TempoControl");
            PitchControl pitch = (PitchControl) midiPlayer.getControl("PitchControl");
            if (tempo != null && pitch != null) {
                int t = tempo.setTempo(180000);
                int r = tempo.setRate(150000);
                int p = pitch.setPitch(4000);
                if (t == 180000 && tempo.getTempo() == 180000
                        && r == 150000 && tempo.getRate() == 150000
                        && p == 4000 && pitch.getPitch() == 4000) {
                    tempoRatePitchOk = 1;
                }
            }
            midiPlayer.prefetch();
            midiPlayer.setLoopCount(-1);
            midiPlayer.start();
            if ("audio/midi".equals(midiPlayer.getContentType()) && midiPlayer.getDuration() >= 500000L) {
                smfQuirkOk = 1;
            }

            // 8. Real-time MIDIControl + device://midi
            midiDevicePlayer = Manager.createPlayer("device://midi");
            midiDevicePlayer.realize();
            MIDIControl mc = (MIDIControl) midiDevicePlayer.getControl("MIDIControl");
            midiDevicePlayer.prefetch();
            midiDevicePlayer.start();
            if (mc != null && !mc.isBankQuerySupported() && midiDevicePlayer.getDuration() == Player.TIME_UNKNOWN) {
                mc.setProgram(0, 1, 24);
                int[] prog = mc.getProgram(0);
                mc.setChannelVolume(0, 90);
                mc.shortMidiEvent(MIDIControl.NOTE_ON, 60, 110);
                byte[] longEv = new byte[] { (byte) 0xF0, 0x7E, (byte) 0xF7, (byte) 0x90, 64, 100 };
                int consumed = mc.longMidiEvent(longEv, 0, longEv.length);
                if (prog[0] == 1 && prog[1] == 24 && mc.getChannelVolume(0) == 90 && consumed == 6) {
                    midiControlOk = 1;
                }
            }

            // 9. Manager.createPlayer(DataSource)
            MemoryDataSource ds = new MemoryDataSource(adpcm, "audio/x-wav");
            dataSourcePlayer = Manager.createPlayer(ds);
            dataSourcePlayer.realize();
            dataSourcePlayer.prefetch();
            dataSourcePlayer.start();
            if ("audio/x-wav".equals(dataSourcePlayer.getContentType())
                    && dataSourcePlayer.getDuration() > 100000L
                    && ds.connected
                    && ds.started) {
                dataSourcePlayer.close();
                if (ds.disconnected) {
                    dataSourceOk = 1;
                }
            }

            // 10. AlertType.playSound(Display)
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

final class MemoryDataSource extends DataSource {
    private final byte[] payload;
    private final String mime;
    boolean connected;
    boolean started;
    boolean disconnected;

    MemoryDataSource(byte[] payload, String mime) {
        super("memory://test");
        this.payload = payload;
        this.mime = mime;
    }

    public String getContentType() {
        return mime;
    }

    public void connect() {
        connected = true;
    }

    public void disconnect() {
        disconnected = true;
    }

    public void start() {
        started = true;
    }

    public void stop() {}

    public SourceStream[] getStreams() {
        return new SourceStream[] { new MemorySourceStream(payload, mime) };
    }

    public Control[] getControls() {
        return new Control[0];
    }

    public Control getControl(String controlType) {
        return null;
    }
}

final class MemorySourceStream implements SourceStream {
    private final byte[] data;
    private final ContentDescriptor descriptor;
    private int pos;

    MemorySourceStream(byte[] data, String mime) {
        this.data = data;
        this.descriptor = new ContentDescriptor(mime);
    }

    public ContentDescriptor getContentDescriptor() {
        return descriptor;
    }

    public long getContentLength() {
        return data.length;
    }

    public int read(byte[] b, int off, int len) {
        if (pos >= data.length) {
            return -1;
        }
        int count = data.length - pos;
        if (count > len) {
            count = len;
        }
        System.arraycopy(data, pos, b, off, count);
        pos += count;
        return count;
    }

    public int getTransferSize() {
        return 128;
    }

    public long seek(long where) {
        pos = (int) where;
        return pos;
    }

    public long tell() {
        return pos;
    }

    public int getSeekType() {
        return RANDOM_ACCESSIBLE;
    }

    public Control[] getControls() {
        return new Control[0];
    }

    public Control getControl(String controlType) {
        return null;
    }
}
