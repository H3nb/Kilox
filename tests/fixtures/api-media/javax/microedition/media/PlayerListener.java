// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declaration. Excluded from fixture JARs.
package javax.microedition.media;
public interface PlayerListener {
    String STARTED = "started";
    String STOPPED = "stopped";
    String END_OF_MEDIA = "endOfMedia";
    String CLOSED = "closed";
    String VOLUME_CHANGED = "volumeChanged";
    void playerUpdate(Player player, String event, Object data);
}
