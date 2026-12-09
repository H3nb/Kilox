// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 MetaDataControl implementation backed by bounded VM Player metadata.
 */
public final class KiloxMetaDataControl implements MetaDataControl {
    private Player player;

    public String[] getKeys() {
        return nativeGetKeys(this.player);
    }

    public String getKeyValue(String key) {
        return nativeGetKeyValue(this.player, key);
    }

    private static native String[] nativeGetKeys(Player player);

    private static native String nativeGetKeyValue(Player player, String key);
}
