// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.protocol;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 DataSource -> InputStream bridge for Manager.createPlayer(DataSource).
 */
public final class KiloxDataSourceHelper extends InputStream {
    private final DataSource source;
    private final SourceStream stream;
    private final byte[] single = new byte[1];

    private KiloxDataSourceHelper(DataSource source, SourceStream stream) {
        this.source = source;
        this.stream = stream;
    }

    public static Player createPlayer(DataSource source) throws IOException, MediaException {
        if (source == null) {
            throw new IllegalArgumentException();
        }
        source.connect();
        SourceStream[] streams = source.getStreams();
        if (streams == null || streams.length == 0 || streams[0] == null) {
            source.disconnect();
            throw new MediaException();
        }
        SourceStream primary = streams[0];
        String mime = source.getContentType();
        if (mime == null) {
            ContentDescriptor descriptor = primary.getContentDescriptor();
            if (descriptor != null) {
                mime = descriptor.getContentType();
            }
        }
        source.start();
        try {
            return Manager.createPlayer(new KiloxDataSourceHelper(source, primary), mime);
        } catch (IOException err) {
            try {
                source.stop();
            } catch (IOException ignored) {
            }
            source.disconnect();
            throw err;
        } catch (MediaException err) {
            try {
                source.stop();
            } catch (IOException ignored) {
            }
            source.disconnect();
            throw err;
        }
    }

    public int read() throws IOException {
        int n = stream.read(single, 0, 1);
        return n <= 0 ? -1 : (single[0] & 0xFF);
    }

    public int read(byte[] b, int off, int len) throws IOException {
        return stream.read(b, off, len);
    }

    public void close() {
        try {
            source.stop();
        } catch (IOException ignored) {
        }
        source.disconnect();
    }
}
