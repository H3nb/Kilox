// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

import com.siemens.mp.misc.NativeMem;
import java.io.IOException;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.ToneControl;

/**
 * Clean-room Siemens MIDP 1.0 Melody backed by JSR-135 ToneControl.
 */
public class Melody extends NativeMem {
    private static Player activePlayer;

    private final byte[] sequence;
    private final int loopCount;

    Melody(byte[] sequence, int loopCount) {
        this.sequence = sequence;
        this.loopCount = loopCount;
    }

    public void play() {
        stop();
        if (sequence == null || sequence.length < 2) {
            return;
        }
        Player created = null;
        try {
            created = Manager.createPlayer(Manager.TONE_DEVICE_LOCATOR);
            created.realize();
            ToneControl control = (ToneControl) created.getControl("ToneControl");
            if (control != null) {
                control.setSequence(sequence);
            }
            if (loopCount != 1) {
                created.setLoopCount(loopCount);
            }
            created.prefetch();
            created.start();
            activePlayer = created;
        } catch (MediaException ignored) {
            closeQuietly(created);
        } catch (IOException ignored) {
            closeQuietly(created);
        } catch (IllegalArgumentException ignored) {
            closeQuietly(created);
        } catch (IllegalStateException ignored) {
            closeQuietly(created);
        }
    }

    public static void stop() {
        Player current = activePlayer;
        activePlayer = null;
        if (current != null) {
            try {
                current.stop();
            } catch (MediaException ignored) {
            } catch (IllegalStateException ignored) {
            }
            closeQuietly(current);
        }
    }

    private static void closeQuietly(Player player) {
        if (player != null) {
            try {
                player.close();
            } catch (IllegalStateException ignored) {
            }
        }
    }
}
