// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

import java.io.IOException;

/**
 * Clean-room Vodafone v10 Sound extension stub.
 */
public class Sound {
    public Sound(byte[] data) {
        if (data == null) {
            throw new NullPointerException();
        }
    }

    public Sound(String resource) throws IOException {
        if (resource == null) {
            throw new NullPointerException();
        }
    }

    public int getSize() {
        return 0;
    }

    public int getUseTracks() {
        return 1;
    }
}
