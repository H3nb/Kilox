// SPDX-License-Identifier: MPL-2.0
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
