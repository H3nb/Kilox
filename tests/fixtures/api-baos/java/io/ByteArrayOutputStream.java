// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only CLDC 1.1 interface subset. Never package this class.
package java.io;

public class ByteArrayOutputStream extends OutputStream {
    protected byte[] buf;
    protected int count;

    public ByteArrayOutputStream() { super(); }
    public ByteArrayOutputStream(int initialSize) { super(); }
    public native void write(int value);
    public native void write(byte[] bytes, int offset, int length);
    public native void reset();
    public native int size();
    public native byte[] toByteArray();
    public native String toString();
}
