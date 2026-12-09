// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;

/**
 * Package-private PlayerListener bridge for Vodafone SoundTrack events.
 */
final class SoundTrackPlayerListener implements PlayerListener {
    private final SoundTrack owner;

    SoundTrackPlayerListener(SoundTrack owner) {
        this.owner = owner;
    }

    public void playerUpdate(Player player, String event, Object eventData) {
        owner.onPlayerUpdate(player, event);
    }
}
