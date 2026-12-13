// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.midlet.MIDlet;
import mmpp.media.MediaPlayer;

public final class MmppMediaMidlet extends MIDlet implements Runnable {
    private final MediaPlayer[] sounds = new MediaPlayer[2];
    static int checks;

    protected void startApp() {
        try {
            MediaPlayer p = sounds[0] = new MediaPlayer();
            p.setVolumeLevel("3");
            p.setMediaLocation("/note.mid");
            p.setPlayBackLoop(true);
            if (p.isPlayBackLoop() && "3".equals(p.getVolumeLevel())) checks |= 1;
            p.start();
            try {
                p.setMediaLocation("/missing.mid");
            } catch (IOException expected) {
                checks |= 2;
            }
            try {
                p.setMediaSource(new byte[] { 0, 1 });
            } catch (IllegalArgumentException expected) {
                checks |= 4;
            }
            try {
                p.setMediaSource(new byte[4], 2, Integer.MAX_VALUE);
            } catch (IndexOutOfBoundsException expected) {
                checks |= 8;
            }
            new Thread(this).start();
        } catch (IOException unexpected) {
            checks = -1;
        }
    }

    public void run() {
        try {
            MediaPlayer p = sounds[0];
            Thread.sleep(100);
            p.pause();
            Thread.sleep(150);
            p.resume();
            Thread.sleep(100);
            p.stop();
            p.resume();
            InputStream stream = getClass().getResourceAsStream("/note.mid");
            byte[] data = new byte[36];
            int n = stream.read(data, 1, 34);
            stream.close();
            MediaPlayer other = sounds[1] = new MediaPlayer();
            other.setMediaSource(data, 1, n);
            other.setVolumeLevel("5");
            other.start();
            checks |= 16;
        } catch (Exception unexpected) {
            checks = -2;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
