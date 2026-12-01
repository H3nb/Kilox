// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 ToneControl implementation delegating sequence synthesis to the VM.
 */
public final class KiloxToneControl implements ToneControl {
    private Player player;

    public void setSequence(byte[] sequence) {
        nativeSetSequence(this.player, sequence);
    }

    private static native void nativeSetSequence(Player player, byte[] sequence);
}
