// SPDX-License-Identifier: GPL-3.0-only
package mmpp.media;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.VolumeControl;

/** LG MMPP audio backed by the session's MMAPI player. */
public class MediaPlayer {
    private Player player;
    private boolean loop;
    private boolean paused;
    private int volume = 5;

    public void setMediaLocation(String location) throws IOException {
        if (location == null) {
            throw new NullPointerException();
        }
        // A location identifies a packaged resource, never a host path.
        String prefix = location.startsWith("/") ? "resource:" : "resource:/";
        try {
            replace(Manager.createPlayer(new StringBuffer(prefix).append(location).toString()));
        } catch (MediaException unsupported) {
            throw new IOException();
        }
    }

    public void setMediaSource(byte[] buffer) {
        setMediaSource(buffer, 0, buffer.length);
    }

    public void setMediaSource(byte[] buffer, int offset, int length) {
        ByteArrayInputStream stream = new ByteArrayInputStream(buffer, offset, length);
        try {
            replace(Manager.createPlayer(stream, null));
        } catch (MediaException invalid) {
            throw new IllegalArgumentException();
        } catch (IOException invalid) {
            throw new IllegalArgumentException();
        }
    }

    private void replace(Player next) throws MediaException {
        // Leave the previous source intact if the new data cannot be decoded.
        try {
            next.realize();
        } catch (MediaException error) {
            next.close();
            throw error;
        }
        if (player != null) {
            player.close();
        }
        player = next;
        paused = false;
        applyVolume();
    }

    public boolean isPlayBackLoop() { return loop; }
    public void setPlayBackLoop(boolean value) { loop = value; }

    public String getVolumeLevel() { return Integer.toString(volume); }

    public void setVolumeLevel(String value) {
        // MMPP specifies a string but no scale. The observed games initialize
        // their decimal volume to 5. Treat 0..5 as the local playback range.
        int level = Integer.parseInt(value);
        volume = level < 0 ? 0 : level > 5 ? 5 : level;
        applyVolume();
    }

    private void applyVolume() {
        if (player != null) {
            VolumeControl control = (VolumeControl) player.getControl("VolumeControl");
            if (control != null) {
                control.setLevel(volume * 20);
            }
        }
    }

    public void start() {
        if (player == null) {
            throw new IllegalStateException();
        }
        stop();
        play();
    }

    private void play() {
        try {
            player.setLoopCount(loop ? -1 : 1);
            player.start();
            paused = false;
        } catch (MediaException failure) {
            throw new IllegalStateException();
        }
    }

    public void pause() {
        if (player != null && player.getState() == Player.STARTED) {
            try {
                player.stop();
                paused = true;
            } catch (MediaException failure) {
                throw new IllegalStateException();
            }
        }
    }

    public void resume() {
        if (paused) {
            play();
        }
    }

    public void stop() {
        if (player != null) {
            try {
                player.stop();
                player.setMediaTime(0L);
                paused = false;
            } catch (MediaException failure) {
                throw new IllegalStateException();
            }
        }
    }
}
