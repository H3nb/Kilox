// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.sound;

import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;

/**
 * Package-private PlayerListener bridge for Nokia UI Sound playback state updates.
 */
final class SoundPlayerListener implements PlayerListener {
    private final Sound owner;

    SoundPlayerListener(Sound owner) {
        this.owner = owner;
    }

    public void playerUpdate(Player player, String event, Object eventData) {
        owner.onPlayerUpdate(player, event);
    }
}
