// SPDX-License-Identifier: GPL-3.0-only
package java.io;

/** Clean-room CLDC 1.1 InterruptedIOException. */
public class InterruptedIOException extends IOException {
    public int bytesTransferred;

    public InterruptedIOException() {
        super();
        this.bytesTransferred = 0;
    }

    public InterruptedIOException(String s) {
        super(s);
        this.bytesTransferred = 0;
    }
}
