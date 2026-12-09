// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

/**
 * Clean-room JSR-75 IllegalModeException.
 */
public class IllegalModeException extends RuntimeException {
    public IllegalModeException() {
        super();
    }

    public IllegalModeException(String detailMessage) {
        super(detailMessage);
    }
}
