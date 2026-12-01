// SPDX-License-Identifier: GPL-3.0-only
package com.samsung.util;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.VolumeControl;

/**
 * Clean-room Samsung MIDP AudioClip extension.
 * TYPE_MIDI and TYPE_MP3 delegate to Kilox's MMAPI Player pipeline; TYPE_MMF remains unsupported.
 */
public class AudioClip {
    public static final int TYPE_MMF = 1;
    public static final int TYPE_MP3 = 2;
    public static final int TYPE_MIDI = 3;

    public static final int STOPPED = 0;
    public static final int PLAYING = 1;
    public static final int PAUSED = 2;

    private int status = STOPPED;
    private Player player;

    public AudioClip(int type, byte[] audioData, int audioOffset, int audioLength) {
        if (audioData == null) {
            throw new NullPointerException();
        }
        if (audioOffset < 0 || audioLength < 0 || audioOffset + audioLength > audioData.length) {
            throw new ArrayIndexOutOfBoundsException();
        }
        String mime = mimeForType(type);
        if (mime != null && audioLength > 0) {
            try {
                ByteArrayInputStream stream = new ByteArrayInputStream(audioData, audioOffset, audioLength);
                this.player = Manager.createPlayer(stream, mime);
                this.player.realize();
                this.player.prefetch();
            } catch (IOException ignored) {
                this.player = null;
            } catch (MediaException ignored) {
                this.player = null;
            }
        }
    }

    public AudioClip(int type, String filename) throws IOException {
        if (filename == null) {
            throw new NullPointerException();
        }
        String mime = mimeForType(type);
        if (mime != null) {
            String path = filename.startsWith("/") ? filename : new StringBuffer().append('/').append(filename).toString();
            InputStream stream = getClass().getResourceAsStream(path);
            if (stream != null) {
                try {
                    this.player = Manager.createPlayer(stream, mime);
                    this.player.realize();
                    this.player.prefetch();
                } catch (MediaException ignored) {
                    this.player = null;
                }
            }
        }
    }

    public static boolean isSupported() {
        // Keep false while TYPE_MMF (SMAF) is unsupported so Samsung MIDlets prefer MMAPI when available.
        return false;
    }

    public void play(int loop, int volume) {
        if (volume < 0 || volume > 5) {
            throw new IllegalArgumentException();
        }
        Player current = this.player;
        if (current != null) {
            try {
                if (current.getState() == Player.STARTED) {
                    current.stop();
                }
                current.setMediaTime(0L);
                int count = (loop <= 0 || loop == 255) ? -1 : loop;
                current.setLoopCount(count);
                VolumeControl vc = (VolumeControl) current.getControl("VolumeControl");
                if (vc != null) {
                    vc.setLevel(volume * 20);
                }
                current.start();
            } catch (MediaException ignored) {
            } catch (IllegalStateException ignored) {
            }
        }
        status = PLAYING;
    }

    public void stop() {
        Player current = this.player;
        if (current != null) {
            try {
                current.stop();
                current.setMediaTime(0L);
            } catch (MediaException ignored) {
            } catch (IllegalStateException ignored) {
            }
        }
        status = STOPPED;
    }

    public void pause() {
        if (status == PLAYING) {
            Player current = this.player;
            if (current != null) {
                try {
                    current.stop();
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
            }
            status = PAUSED;
        }
    }

    public void resume() {
        if (status == PAUSED) {
            Player current = this.player;
            if (current != null) {
                try {
                    current.start();
                } catch (MediaException ignored) {
                } catch (IllegalStateException ignored) {
                }
            }
            status = PLAYING;
        }
    }

    public int getStatus() {
        if (status == PLAYING && this.player != null && this.player.getState() != Player.STARTED) {
            status = STOPPED;
        }
        return status;
    }

    private static String mimeForType(int type) {
        if (type == TYPE_MIDI) {
            return "audio/midi";
        }
        if (type == TYPE_MP3) {
            return "audio/mpeg";
        }
        return null;
    }
}
