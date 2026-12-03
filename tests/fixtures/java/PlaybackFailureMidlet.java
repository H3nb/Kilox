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
    static int aacQueries;
    static int aacStreamUnsupported;
    static int aacLocatorUnsupported;
    static int amrContainer;
    private Player stream;
    private Player locator;

    protected void startApp() {
        if (hasAac(Manager.getSupportedContentTypes(null))) aacQueries |= 1;
        if (hasAac(Manager.getSupportedContentTypes("resource"))) aacQueries |= 2;
        if (Manager.getSupportedProtocols("audio/aac").length == 1) aacQueries |= 4;
        if (Manager.getSupportedProtocols("audio/mp4a-latm").length != 0) failures++;
        try {
            InputStream source = getClass().getResourceAsStream("/audio/tone.mp3");
            stream = Manager.createPlayer(new PlaybackFailureStream(source), "audio/mpeg");
            stream.addPlayerListener(this);
            stream.setLoopCount(-1);
            stream.start();

            InputStream amr = getClass().getResourceAsStream("/audio/amr.3gp");
            Player amrPlayer = Manager.createPlayer(amr, "audio/3gpp");
            amrPlayer.start();
            if (amrPlayer.getState() == Player.STARTED
                    && "audio/amr".equals(amrPlayer.getContentType())
                    && Manager.getSupportedProtocols("audio/3gpp").length == 1) amrContainer = 1;
            amrPlayer.close();

            InputStream aac = getClass().getResourceAsStream("/audio/tone.m4a");
            try {
                Manager.createPlayer(aac, "audio/aac").close();
            } catch (MediaException unsupported) {
                aacStreamUnsupported++;
                aac.close();
            }

            try {
                locator = Manager.createPlayer("resource:/audio/tone.m4a");
            } catch (MediaException unsupported) {
                aacLocatorUnsupported++;
                return;
            }
            locator.addPlayerListener(this);
            locator.setLoopCount(-1);
            locator.start();
        } catch (IOException error) {
            failures++;
        } catch (MediaException error) {
            failures++;
        }
    }

    private static boolean hasAac(String[] types) {
        for (int i = 0; i < types.length; i++) {
            if ("audio/aac".equals(types[i])) return true;
        }
        return false;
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
