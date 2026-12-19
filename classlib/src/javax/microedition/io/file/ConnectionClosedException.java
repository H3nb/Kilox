// SPDX-License-Identifier: MPL-2.0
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
