// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.protocol;

import java.io.IOException;
import javax.microedition.media.Controllable;

/** Clean-room JSR-135 DataSource base class. */
public abstract class DataSource implements Controllable {
    private final String sourceLocator;

    public DataSource(String locator) {
        this.sourceLocator = locator;
    }

    public String getLocator() {
        return sourceLocator;
    }

    protected void initCheck() {
        if (sourceLocator == null) {
            throw new IllegalStateException();
        }
    }

    public abstract String getContentType();

    public abstract void connect() throws IOException;

    public abstract void disconnect();

    public abstract void start() throws IOException;

    public abstract void stop() throws IOException;

    public abstract SourceStream[] getStreams();
}
