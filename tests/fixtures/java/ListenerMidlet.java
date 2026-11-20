// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.IOException;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;
import javax.microedition.media.control.VolumeControl;
import javax.microedition.midlet.MIDlet;

public final class ListenerMidlet extends MIDlet implements PlayerListener {
    static int order;
    static int resumed;
    static int removedCalls;
    static int errors;
    static int closedGuard;
    private Player player;

    protected void startApp() {
        PlayerListener removed = new RemovedListener();
        try {
            player = Manager.createPlayer("resource:/audio/wave.wav");
            player.addPlayerListener(null);
            player.removePlayerListener(null);
            player.addPlayerListener(this);
            player.addPlayerListener(this);
            player.addPlayerListener(removed);
            player.removePlayerListener(removed);
            player.removePlayerListener(removed);
            player.setLoopCount(2);
            player.start();
        } catch (IOException error) {
            errors++;
        } catch (MediaException error) {
            errors++;
        }
    }

    public void playerUpdate(Player source, String event, Object data) {
        if (source != player) {
            errors++;
        }
        int digit;
        if (event == PlayerListener.STARTED) {
            digit = 1;
            if (((Long)data).longValue() != 0L) errors++;
        } else if (event == PlayerListener.END_OF_MEDIA) {
            digit = 2;
            if (((Long)data).longValue() != 10000L) errors++;
        } else if (event == PlayerListener.STOPPED) {
            digit = 3;
            if (((Long)data).longValue() != 0L) errors++;
        } else if (event == PlayerListener.VOLUME_CHANGED) {
            digit = 4;
            if (data != source) errors++;
        } else if (event == PlayerListener.CLOSED) {
            digit = 5;
            if (data != null || source.getState() != Player.CLOSED) errors++;
        } else {
            errors++;
            return;
        }
        order = order * 10 + digit;
        if (order == 1) {
            try {
                Thread.sleep(15);
                resumed = 1;
            } catch (InterruptedException unexpected) {
                errors++;
            }
        }
    }

    protected void pauseApp() {
        try {
            player.start();
            player.stop();
            ((VolumeControl)player.getControl("VolumeControl")).setLevel(60);
            player.close();
            try {
                player.removePlayerListener(null);
            } catch (IllegalStateException expected) {
                closedGuard = 1;
            }
        } catch (MediaException error) {
            errors++;
        }
    }

    protected void destroyApp(boolean unconditional) {}
}

final class RemovedListener implements PlayerListener {
    public void playerUpdate(Player player, String event, Object data) {
        ListenerMidlet.removedCalls++;
    }
}
