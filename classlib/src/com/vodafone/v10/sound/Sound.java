// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;

/**
 * Clean-room Vodafone VSCL 1.0/1.1 Sound data holder backed by MMAPI/kilox-audio.
 */
public class Sound {
    private static final int MAX_SOUND_BYTES = 4 * 1024 * 1024;
    private static final String RESOURCE_PREFIX = "resource://";

    private final byte[] data;

    public Sound(byte[] data) {
        if (data == null) {
            throw new NullPointerException();
        }
        if (data.length == 0 || data.length > MAX_SOUND_BYTES) {
            throw new IllegalArgumentException();
        }
        byte[] copy = new byte[data.length];
        System.arraycopy(data, 0, copy, 0, data.length);
        validateFormat(copy);
        this.data = copy;
    }

    public Sound(String url) throws IOException {
        if (url == null) {
            throw new NullPointerException();
        }
        String path = normalizeResourcePath(url);
        InputStream in = Sound.class.getResourceAsStream(path);
        if (in == null) {
            throw new IOException("Sound resource not found");
        }
        byte[] loaded;
        try {
            loaded = readBounded(in);
        } finally {
            try {
                in.close();
            } catch (IOException ignored) {
            }
        }
        if (loaded.length == 0) {
            throw new IllegalArgumentException();
        }
        validateFormat(loaded);
        this.data = loaded;
    }

    public int getSize() {
        return data.length;
    }

    public int getUseTracks() {
        return 1;
    }

    byte[] getData() {
        return data;
    }

    private static String normalizeResourcePath(String url) {
        String path = url;
        if (path.startsWith(RESOURCE_PREFIX)) {
            path = path.substring(RESOURCE_PREFIX.length());
        }
        if (path.length() == 0) {
            throw new IllegalArgumentException();
        }
        if (path.charAt(0) != '/') {
            path = new StringBuffer("/").append(path).toString();
        }
        return path;
    }

    private static byte[] readBounded(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[2048];
        int total = 0;
        int n;
        while ((n = in.read(buf, 0, buf.length)) != -1) {
            total += n;
            if (total > MAX_SOUND_BYTES) {
                throw new IOException("Sound resource exceeds limit");
            }
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    private static void validateFormat(byte[] bytes) {
        Player probe = null;
        try {
            probe = Manager.createPlayer(new ByteArrayInputStream(bytes), null);
        } catch (MediaException e) {
            throw new IllegalArgumentException();
        } catch (IOException e) {
            throw new IllegalArgumentException();
        } finally {
            if (probe != null) {
                try {
                    probe.close();
                } catch (IllegalStateException ignored) {
                }
            }
        }
    }
}
