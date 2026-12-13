// SPDX-License-Identifier: GPL-3.0-only
import com.siemens.mp.media.Manager;
import com.siemens.mp.media.MediaException;
import com.siemens.mp.media.Player;
import com.siemens.mp.media.control.VolumeControl;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import javax.microedition.midlet.MIDlet;

public final class SiemensMediaMidlet extends MIDlet {
    private final Player[] players = new Player[2];
    static int checks;

    protected void startApp() {
        try {
            Player p = players[0] = Manager.createPlayer("/note.mid");
            if (p.getState() == Player.UNREALIZED) checks |= 1;
            try {
                p.getControl("VolumeControl");
            } catch (IllegalStateException expected) {
                checks |= 2;
            }
            p.realize();
            p.prefetch();
            VolumeControl v = (VolumeControl) p.getControl("VolumeControl");
            if (v == p.getControl("com.siemens.mp.media.control.VolumeControl")
                    && v == p.getControls()[0] && p.getControl("MissingControl") == null
                    && v.setLevel(64) == 64) checks |= 4;
            p.setLoopCount(2);
            p.start();
            if (p.getState() == Player.STARTED) checks |= 8;

            Player q = players[1] = Manager.createPlayer(
                    getClass().getResourceAsStream("/note.mid"), "audio/x-mid");
            q.prefetch();
            q.start();
            q.stop();
            q.close();
            if (q.getState() == Player.CLOSED) checks |= 16;
            try {
                Manager.createPlayer("/missing.mid");
            } catch (IOException expected) {
                checks |= 32;
            }
            try {
                Manager.createPlayer(new ByteArrayInputStream(new byte[] { 1, 2 }), "audio/x-mid");
            } catch (MediaException expected) {
                checks |= 64;
            }
            try {
                Manager.createPlayer("http://invalid.example/note.mid");
            } catch (MediaException expected) {
                checks |= 128;
            }
        } catch (Exception unexpected) {
            checks = -1;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
