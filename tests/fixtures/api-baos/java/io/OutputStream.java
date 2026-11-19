// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only CLDC 1.1 interface subset. Never package this class.
package java.io;

public abstract class OutputStream {
    public OutputStream() { super(); }
    public abstract void write(int value) throws IOException;
    public native void write(byte[] bytes) throws IOException;
    public native void write(byte[] bytes, int offset, int length) throws IOException;
}
