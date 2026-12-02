// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;
import javax.microedition.midlet.MIDlet;

public final class PlaybackFailureMidlet extends MIDlet implements PlayerListener {
    static int streamOrder;
    static int locatorOrder;
    static int closes;
    static int failures;
    private Player stream;
    private Player locator;

    protected void startApp() {
        try {
            InputStream source = getClass().getResourceAsStream("/audio/tone.mp3");
            stream = Manager.createPlayer(new PlaybackFailureStream(source), "audio/mpeg");
            stream.addPlayerListener(this);
            stream.setLoopCount(-1);
            stream.start();

            locator = Manager.createPlayer("resource:/audio/tone.m4a");
            locator.addPlayerListener(this);
            locator.setLoopCount(-1);
            locator.start();
        } catch (IOException error) {
            failures++;
        } catch (MediaException error) {
            failures++;
        }
    }

    public void playerUpdate(Player player, String event, Object data) {
        if (player != stream && player != locator) {
            failures++;
            return;
        }
        int digit;
        if (event == PlayerListener.STARTED) {
            digit = 1;
            if (!(data instanceof Long) || ((Long)data).longValue() != 0L) failures++;
        } else if (event == PlayerListener.ERROR) {
            digit = 2;
            if (!(data instanceof String) || !"Compressed audio playback failed".equals(data)) failures++;
            if (player.getState() != Player.CLOSED) failures++;
            if (player == stream && closes != 1) failures++;
            try {
                player.getMediaTime();
                failures++;
            } catch (IllegalStateException expected) {
                // CLOSED players reject further playback operations.
            }
        } else {
            failures++;
            return;
        }
        if (player == stream) streamOrder = streamOrder * 10 + digit;
        else locatorOrder = locatorOrder * 10 + digit;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class PlaybackFailureStream extends InputStream {
    private final InputStream stream;

    PlaybackFailureStream(InputStream stream) { this.stream = stream; }

    public int read() throws IOException { return stream.read(); }

    public int read(byte[] data, int offset, int length) throws IOException {
        return stream.read(data, offset, length);
    }

    public void close() throws IOException {
        PlaybackFailureMidlet.closes++;
        stream.close();
        throw new IOException();
    }
}
