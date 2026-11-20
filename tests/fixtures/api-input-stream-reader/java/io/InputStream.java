// SPDX-License-Identifier: GPL-3.0-only
package java.io;

// Compile-only CLDC 1.1 declaration; never package this class.
public abstract class InputStream {
    protected InputStream() {}
    public abstract int read() throws IOException;
    public void close() throws IOException {}
}
