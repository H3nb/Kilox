// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room UnsupportedOperationException for J2ME/Java SE compatibility. */
public class UnsupportedOperationException extends RuntimeException {
    public UnsupportedOperationException() {
        super();
    }

    public UnsupportedOperationException(String message) {
        super(message);
    }
}
