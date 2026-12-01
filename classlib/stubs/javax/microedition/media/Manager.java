// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.protocol.DataSource;

public final class Manager {
    public static final String TONE_DEVICE_LOCATOR = "device://tone";
    public static final String MIDI_DEVICE_LOCATOR = "device://midi";

    private Manager() {}

    public static Player createPlayer(String locator) throws IOException, MediaException {
        throw new MediaException();
    }

    public static Player createPlayer(InputStream stream, String type) throws IOException, MediaException {
        throw new MediaException();
    }

    public static Player createPlayer(DataSource source) throws IOException, MediaException {
        throw new MediaException();
    }

    public static void playTone(int note, int duration, int volume) throws MediaException {
        throw new MediaException();
    }

    public static String[] getSupportedContentTypes(String protocol) {
        return new String[0];
    }

    public static String[] getSupportedProtocols(String contentType) {
        return new String[0];
    }
}
