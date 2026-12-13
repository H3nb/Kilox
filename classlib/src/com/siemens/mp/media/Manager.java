// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

import java.io.IOException;
import java.io.InputStream;

public final class Manager {
    private Manager() {}

    public static Player createPlayer(String locator) throws IOException, MediaException {
        if (locator == null) {
            throw new MediaException();
        }
        // Siemens MIDlets also supply absolute paths inside their own JAR.
        if (locator.startsWith("/")) {
            locator = new StringBuffer("resource:").append(locator).toString();
        }
        try {
            return new KiloxPlayer(javax.microedition.media.Manager.createPlayer(locator));
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }

    public static Player createPlayer(InputStream stream, String type)
            throws IOException, MediaException {
        if (stream == null) {
            throw new MediaException();
        }
        try {
            return new KiloxPlayer(javax.microedition.media.Manager.createPlayer(stream, type));
        } catch (javax.microedition.media.MediaException e) {
            throw new MediaException();
        }
    }
}
