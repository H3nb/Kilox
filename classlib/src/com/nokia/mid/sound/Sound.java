// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.sound;

import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;
import javax.microedition.media.control.VolumeControl;

/**
 * Clean-room Nokia UI 1.1 Sound backed by Kilox's VM audio Player pipeline.
 */
public class Sound {
    public static final int SOUND_PLAYING = 0;
    public static final int SOUND_STOPPED = 1;
    public static final int SOUND_UNINITIALIZED = 3;
    public static final int FORMAT_TONE = 1;
    public static final int FORMAT_WAV = 5;

    private int state;
    private int gain;
    private boolean hasPlayed;
    private SoundListener listener;
    private Player player;
    private SoundPlayerListener playerListener;

    public Sound(byte[] data, int type) {
        this.state = SOUND_UNINITIALIZED;
        this.gain = 255;
        this.hasPlayed = false;
        init(data, type);
    }

    public Sound(int freq, long duration) {
        this.state = SOUND_UNINITIALIZED;
        this.gain = 255;
        this.hasPlayed = false;
        init(freq, duration);
    }

    public void init(byte[] data, int type) {
        release();
        if (data == null) {
            throw new NullPointerException();
        }
        if (type != FORMAT_TONE && type != FORMAT_WAV) {
            throw new IllegalArgumentException();
        }
        Player created = nativeCreateDataPlayer(data, type);
        attachPlayer(created);
        this.hasPlayed = false;
        setState(SOUND_STOPPED);
    }

    public void init(int freq, long duration) {
        release();
        if (freq < 0 || duration <= 0L) {
            throw new IllegalArgumentException();
        }
        Player created = nativeCreateFreqPlayer(freq, duration);
        attachPlayer(created);
        this.hasPlayed = false;
        setState(SOUND_STOPPED);
    }

    public void play(int loop) {
        if (loop < 0) {
            throw new IllegalArgumentException();
        }
        if (this.state == SOUND_UNINITIALIZED) {
            return;
        }
        // Only invalid OTA data initializes a stopped Sound without a player.
        // Nokia UI 1.1 permits reporting corrupt data on each play attempt.
        if (this.player == null) {
            throw new IllegalArgumentException();
        }
        try {
            if (this.state == SOUND_PLAYING || this.player.getState() == Player.STARTED) {
                try {
                    this.player.stop();
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
                setState(SOUND_STOPPED);
            }
            this.player.setMediaTime(0L);
            this.player.setLoopCount(loop == 0 ? -1 : loop);
            applyGain();
            this.player.start();
            this.hasPlayed = true;
            setState(SOUND_PLAYING);
        } catch (MediaException ignored) {
            setState(SOUND_STOPPED);
        } catch (IllegalStateException ignored) {
            setState(SOUND_STOPPED);
        }
    }

    public void stop() {
        if (this.state == SOUND_PLAYING) {
            if (this.player != null) {
                try {
                    this.player.stop();
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
            }
            setState(SOUND_STOPPED);
        }
    }

    public void resume() {
        if (this.state == SOUND_STOPPED && this.hasPlayed && this.player != null) {
            try {
                applyGain();
                this.player.start();
                setState(SOUND_PLAYING);
            } catch (MediaException ignored) {
            } catch (IllegalStateException ignored) {
            }
        }
    }

    public void release() {
        if (this.state == SOUND_PLAYING) {
            stop();
        }
        closeCurrentPlayer();
        this.hasPlayed = false;
        if (this.state != SOUND_UNINITIALIZED) {
            setState(SOUND_UNINITIALIZED);
        }
    }

    public int getState() {
        return this.state;
    }

    public int getGain() {
        return this.gain;
    }

    public void setGain(int gain) {
        if (gain < 0) {
            this.gain = 0;
        } else if (gain > 255) {
            this.gain = 255;
        } else {
            this.gain = gain;
        }
        applyGain();
    }

    public void setSoundListener(SoundListener listener) {
        this.listener = listener;
    }

    public static int getConcurrentSoundCount(int type) {
        if (type == FORMAT_TONE || type == FORMAT_WAV) {
            return 1;
        }
        throw new IllegalArgumentException();
    }

    public static int[] getSupportedFormats() {
        return new int[] { FORMAT_TONE, FORMAT_WAV };
    }

    void onPlayerUpdate(Player source, String event) {
        if (source != this.player) {
            return;
        }
        if (PlayerListener.END_OF_MEDIA.equals(event) && source.getState() != Player.STARTED) {
            this.hasPlayed = false;
            setState(SOUND_STOPPED);
        }
    }

    private void attachPlayer(Player created) {
        this.player = created;
        if (created == null) {
            return;
        }
        if (this.playerListener == null) {
            this.playerListener = new SoundPlayerListener(this);
        }
        try {
            created.addPlayerListener(this.playerListener);
            created.realize();
            created.prefetch();
            applyGain();
        } catch (MediaException ignored) {
        } catch (IllegalStateException ignored) {
        }
    }

    private void closeCurrentPlayer() {
        Player old = this.player;
        this.player = null;
        if (old != null) {
            try {
                if (this.playerListener != null) {
                    old.removePlayerListener(this.playerListener);
                }
                old.close();
            } catch (IllegalStateException ignored) {
            }
        }
    }

    private void applyGain() {
        Player current = this.player;
        if (current == null || current.getState() < Player.REALIZED) {
            return;
        }
        try {
            VolumeControl vc = (VolumeControl) current.getControl("VolumeControl");
            if (vc != null) {
                int level = this.gain == 0 ? 0 : Math.max(1, (this.gain * 100 + 127) / 255);
                vc.setLevel(level);
            }
        } catch (IllegalStateException ignored) {
        }
    }

    private void setState(int next) {
        if (this.state != next) {
            this.state = next;
            SoundListener l = this.listener;
            if (l != null) {
                l.soundStateChanged(this, next);
            }
        }
    }

    private static native Player nativeCreateFreqPlayer(int freq, long duration);
    private static native Player nativeCreateDataPlayer(byte[] data, int type);
}
