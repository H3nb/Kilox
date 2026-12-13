// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

import com.siemens.mp.media.control.VolumeControl;

/** Keep playback state, timing and resource ownership in the MMAPI player. */
final class KiloxPlayer implements Player {
    private final javax.microedition.media.Player player;
    private VolumeControl volume;

    KiloxPlayer(javax.microedition.media.Player player) {
        this.player = player;
    }

    public void realize() throws MediaException {
        try {
            player.realize();
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public void prefetch() throws MediaException {
        try {
            player.prefetch();
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public void start() throws MediaException {
        try {
            player.start();
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public void stop() throws MediaException {
        try {
            player.stop();
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public long setMediaTime(long now) throws MediaException {
        try {
            return player.setMediaTime(now);
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public int getState() { return player.getState(); }
    public void setLoopCount(int count) { player.setLoopCount(count); }
    public long getDuration() { return player.getDuration(); }
    public long getMediaTime() { return player.getMediaTime(); }
    public String getContentType() { return player.getContentType(); }
    public void deallocate() { player.deallocate(); }
    public void close() { player.close(); }

    public Control getControl(String type) {
        // Check the underlying lifecycle even when the control is cached.
        javax.microedition.media.Control control = player.getControl("VolumeControl");
        if (type == null) {
            throw new IllegalArgumentException();
        }
        if (control == null || !("VolumeControl".equals(type)
                || "com.siemens.mp.media.control.VolumeControl".equals(type))) {
            return null;
        }
        if (volume == null) {
            volume = new KiloxVolume((javax.microedition.media.control.VolumeControl) control);
        }
        return volume;
    }

    public Control[] getControls() {
        Control control = getControl("VolumeControl");
        return control == null ? new Control[0] : new Control[] { control };
    }
}
