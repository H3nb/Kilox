// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.InputStream;
import java.io.IOException;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.VolumeControl;
import javax.microedition.midlet.MIDlet;

public final class WaveMidlet extends MIDlet {
    private Player player;
    static int reads;
    static int closes;
    static int ready;
    static int verified;

    protected void startApp() {
        InputStream resource = getClass().getResourceAsStream("wave.wav");
        InputStream source = new ShortReads(resource);
        try {
            player = Manager.createPlayer(source, null);
            if (player.getState() != Player.UNREALIZED) return;
            player.realize();
            if (player.getState() != Player.REALIZED ||
                !"audio/x-wav".equals(player.getContentType()) ||
                player.getDuration() != 10000L) return;
            player.prefetch();
            VolumeControl gain = (VolumeControl) player.getControl("VolumeControl");
            if (player.getControls().length != 1 || gain.setLevel(45) != 45) return;
            gain.setMute(true);
            if (!gain.isMuted() || gain.getLevel() != 45) return;
            gain.setMute(false);
            player.setLoopCount(2);
            if (player.setMediaTime(2000L) != 2000L) return;
            player.start();
            if (player.getState() == Player.STARTED) ready = 1;
        } catch (IOException error) {
            ready = -1;
        } catch (MediaException error) {
            ready = -2;
        }
    }

    protected void pauseApp() {
        try {
            if (player.getState() != Player.PREFETCHED ||
                player.getMediaTime() != 10000L) return;
            player.start();
            player.stop();
            if (player.getMediaTime() != 0L) return;
            player.deallocate();
            if (player.getState() != Player.REALIZED) return;

            Player direct = Manager.createPlayer("resource:/audio/wave.wav");
            String[] resource = Manager.getSupportedContentTypes("resource");
            String[] device = Manager.getSupportedContentTypes("device");
            String[] midi = Manager.getSupportedProtocols("audio/midi");
            String[] tones = Manager.getSupportedProtocols("audio/x-tone-seq");
            if (direct.getDuration() != 10000L ||
                resource.length != 8 || !has(resource, "audio/x-wav") ||
                !has(resource, "audio/midi") || !has(resource, "audio/amr") ||
                !has(resource, "audio/mpeg") || !has(resource, "audio/imelody") ||
                !has(resource, "application/vnd.smaf") || !has(resource, "audio/mp4") ||
                !has(resource, "audio/3gpp") ||
                device.length != 2 || !has(device, "audio/midi") ||
                !has(device, "audio/x-tone-seq") ||
                Manager.getSupportedProtocols("audio/x-wav").length != 1 ||
                midi.length != 2 || !has(midi, "device") || !has(midi, "resource") ||
                tones.length != 1 || !"device".equals(tones[0]) ||
                Manager.getSupportedProtocols("audio/aac").length != 0 ||
                Manager.getSupportedProtocols("video/mp4").length != 0 ||
                Manager.getSupportedProtocols("video/3gpp").length != 0 ||
                Manager.getSupportedContentTypes("http").length != 0) return;
            direct.close();

            player.close();
            player.close();
            if (player.getState() != Player.CLOSED || closes != 1) return;
            try {
                player.getDuration();
                return;
            } catch (IllegalStateException expected) {}
            try {
                Manager.createPlayer("capture://audio");
                return;
            } catch (MediaException expected) {}
            try {
                Manager.createPlayer("resource:/audio/bad.wav");
                return;
            } catch (MediaException expected) {}
            verified = 1;
        } catch (IOException error) {
            verified = -1;
        } catch (MediaException error) {
            verified = -2;
        }
    }

    private static boolean has(String[] values, String value) {
        for (int i = 0; i < values.length; i++) {
            if (value.equals(values[i])) return true;
        }
        return false;
    }

    protected void destroyApp(boolean unconditional) {}
}

final class ShortReads extends InputStream {
    private InputStream source;

    public ShortReads(InputStream source) { this.source = source; }
    public int read() throws IOException { return source.read(); }

    public int read(byte[] buffer, int offset, int length) throws IOException {
        WaveMidlet.reads++;
        return source.read(buffer, offset, length > 9 ? 9 : length);
    }

    public void close() throws IOException {
        WaveMidlet.closes++;
        source.close();
    }
}
