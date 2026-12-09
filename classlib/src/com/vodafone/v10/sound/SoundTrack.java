// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;
import javax.microedition.media.control.VolumeControl;

/**
 * Clean-room Vodafone VSCL 1.0/1.1 SoundTrack backed by Kilox's MMAPI Player pipeline.
 */
public class SoundTrack {
    public static final int NO_DATA = 0;
    public static final int READY = 1;
    public static final int PLAYING = 2;
    public static final int PAUSED = 3;

    private static final int DEFAULT_VOLUME = 100;
    private static final int DEFAULT_PANPOT = 64;
    private static final int MAX_SLAVES = 4;

    private final int id;
    private Sound sound;
    private int state = NO_DATA;
    private int volume = DEFAULT_VOLUME;
    private int panpot = DEFAULT_PANPOT;
    private boolean muted = false;
    private SoundTrackListener listener;
    private Player player;
    private SoundTrackPlayerListener playerListener;
    private SoundTrack syncMaster;
    private final SoundTrack[] syncSlaves = new SoundTrack[MAX_SLAVES];
    private int syncSlaveCount = 0;

    SoundTrack(int id) {
        this.id = id;
    }

    public void setSound(Sound p) {
        if (p == null) {
            throw new NullPointerException();
        }
        if (state == PLAYING || state == PAUSED) {
            throw new IllegalStateException();
        }
        closeCurrentPlayer();
        Player created = null;
        try {
            created = Manager.createPlayer(new ByteArrayInputStream(p.getData()), null);
            if (playerListener == null) {
                playerListener = new SoundTrackPlayerListener(this);
            }
            created.addPlayerListener(playerListener);
            created.realize();
            created.prefetch();
        } catch (MediaException e) {
            closePlayerQuietly(created);
            throw new RuntimeException();
        } catch (IOException e) {
            closePlayerQuietly(created);
            throw new RuntimeException();
        }
        this.player = created;
        this.sound = p;
        this.state = READY;
        applyVolumeAndMute();
    }

    public Sound getSound() {
        return sound;
    }

    public void removeSound() {
        if (state == PLAYING || state == PAUSED) {
            throw new IllegalStateException();
        }
        clearSyncRelations();
        closeCurrentPlayer();
        this.sound = null;
        this.state = NO_DATA;
    }

    public void play() {
        play(1);
    }

    public void play(int loop) {
        if (syncMaster != null) {
            return;
        }
        if (loop < 0 || loop > 255) {
            throw new IllegalArgumentException();
        }
        if (state == PLAYING || state == NO_DATA || player == null) {
            return;
        }
        startSelf(loop);
        for (int i = 0; i < syncSlaveCount; i++) {
            SoundTrack slave = syncSlaves[i];
            if (slave != null && slave.state == READY && slave.player != null) {
                slave.startSelf(loop);
            }
        }
    }

    public void stop() {
        if (syncMaster != null) {
            return;
        }
        stopSelf();
        for (int i = 0; i < syncSlaveCount; i++) {
            SoundTrack slave = syncSlaves[i];
            if (slave != null) {
                slave.stopSelf();
            }
        }
    }

    public void pause() {
        if (state == PLAYING && player != null) {
            try {
                player.stop();
            } catch (MediaException e) {
                throw new RuntimeException();
            } catch (IllegalStateException e) {
                throw new RuntimeException();
            }
            state = PAUSED;
            notifyEvent(SoundEventType.EV_PAUSE);
        }
    }

    public void resume() {
        if (state == PAUSED && player != null) {
            try {
                applyVolumeAndMute();
                player.start();
            } catch (MediaException e) {
                throw new RuntimeException();
            } catch (IllegalStateException e) {
                throw new RuntimeException();
            }
            state = PLAYING;
        }
    }

    public void mute(boolean mute) {
        this.muted = mute;
        applyVolumeAndMute();
    }

    public boolean isMute() {
        return muted;
    }

    public int getState() {
        return state;
    }

    public void setVolume(int value) {
        if (value < 0 || value > 127) {
            throw new IllegalArgumentException();
        }
        this.volume = value;
        applyVolumeAndMute();
    }

    public int getVolume() {
        return volume;
    }

    public void setPanpot(int value) {
        if (value < 0 || value > 127) {
            throw new IllegalArgumentException();
        }
        this.panpot = value;
    }

    public int getPanpot() {
        return panpot;
    }

    public void setSubjectTo(SoundTrack master) {
        if (master == null) {
            if (state == PLAYING || state == PAUSED) {
                throw new IllegalStateException();
            }
            if (syncMaster != null) {
                if (syncMaster.state == PLAYING || syncMaster.state == PAUSED) {
                    throw new IllegalStateException();
                }
                syncMaster.removeSlave(this);
                syncMaster = null;
            }
            return;
        }
        if (master == this) {
            throw new IllegalArgumentException();
        }
        if (state == PLAYING || state == PAUSED
                || master.state == PLAYING || master.state == PAUSED) {
            throw new IllegalStateException();
        }
        if (syncMaster != null || syncSlaveCount > 0 || master.syncMaster != null) {
            throw new IllegalStateException();
        }
        master.addSlave(this);
        this.syncMaster = master;
    }

    public SoundTrack getSyncMaster() {
        return syncMaster;
    }

    public int getID() {
        return id;
    }

    public void setEventListener(SoundTrackListener l) {
        this.listener = l;
    }

    void onPlayerUpdate(Player source, String event) {
        if (source != this.player) {
            return;
        }
        if (PlayerListener.END_OF_MEDIA.equals(event) && source.getState() != Player.STARTED) {
            if (this.state == PLAYING) {
                this.state = READY;
                notifyEvent(SoundEventType.EV_END);
            }
        }
    }

    void forceStopAndClear() {
        stopSelf();
        clearSyncRelations();
        closeCurrentPlayer();
        this.sound = null;
        this.state = NO_DATA;
    }

    void resetForDispose() {
        forceStopAndClear();
        this.listener = null;
        this.volume = DEFAULT_VOLUME;
        this.panpot = DEFAULT_PANPOT;
        this.muted = false;
    }

    private void startSelf(int loop) {
        Player current = this.player;
        if (current == null) {
            return;
        }
        try {
            if (current.getState() == Player.STARTED) {
                current.stop();
            }
            current.setMediaTime(0L);
            current.setLoopCount(loop == 0 ? -1 : loop);
            applyVolumeAndMute();
            current.start();
            this.state = PLAYING;
        } catch (MediaException e) {
            this.state = READY;
            throw new RuntimeException();
        } catch (IllegalStateException e) {
            this.state = READY;
            throw new RuntimeException();
        }
    }

    private void stopSelf() {
        if (state == PLAYING || state == PAUSED) {
            Player current = this.player;
            if (current != null) {
                try {
                    current.stop();
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
                try {
                    current.setMediaTime(0L);
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
            }
            state = sound != null ? READY : NO_DATA;
        }
    }

    private void closeCurrentPlayer() {
        Player old = this.player;
        this.player = null;
        closePlayerQuietly(old);
    }

    private void closePlayerQuietly(Player target) {
        if (target != null) {
            try {
                if (this.playerListener != null) {
                    target.removePlayerListener(this.playerListener);
                }
                target.close();
            } catch (IllegalStateException ignored) {
            }
        }
    }

    private void applyVolumeAndMute() {
        Player current = this.player;
        if (current == null || current.getState() < Player.REALIZED) {
            return;
        }
        try {
            VolumeControl vc = (VolumeControl) current.getControl("VolumeControl");
            if (vc != null) {
                int level = volume == 0 ? 0 : Math.max(1, (volume * 100 + 63) / 127);
                vc.setLevel(level);
                vc.setMute(muted);
            }
        } catch (IllegalStateException ignored) {
        }
    }

    private void notifyEvent(int event) {
        SoundTrackListener l = this.listener;
        if (l != null) {
            l.eventOccurred(event);
        }
    }

    private void addSlave(SoundTrack slave) {
        for (int i = 0; i < syncSlaveCount; i++) {
            if (syncSlaves[i] == slave) {
                return;
            }
        }
        if (syncSlaveCount < syncSlaves.length) {
            syncSlaves[syncSlaveCount++] = slave;
        }
    }

    private void removeSlave(SoundTrack slave) {
        for (int i = 0; i < syncSlaveCount; i++) {
            if (syncSlaves[i] == slave) {
                for (int j = i; j < syncSlaveCount - 1; j++) {
                    syncSlaves[j] = syncSlaves[j + 1];
                }
                syncSlaves[--syncSlaveCount] = null;
                return;
            }
        }
    }

    private void clearSyncRelations() {
        if (syncMaster != null) {
            syncMaster.removeSlave(this);
            syncMaster = null;
        }
        for (int i = 0; i < syncSlaveCount; i++) {
            SoundTrack slave = syncSlaves[i];
            if (slave != null) {
                slave.syncMaster = null;
                syncSlaves[i] = null;
            }
        }
        syncSlaveCount = 0;
    }
}
