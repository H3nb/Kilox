// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

/**
 * Clean-room JSR-75 ConnectionClosedException.
 */
public class ConnectionClosedException extends RuntimeException {
    public ConnectionClosedException() {
        super();
    }

    public ConnectionClosedException(String detailMessage) {
        super(detailMessage);
    }
}
