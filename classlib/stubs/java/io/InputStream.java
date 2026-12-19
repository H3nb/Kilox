// SPDX-License-Identifier: MPL-2.0
package java.io;

/** Compile-time stub matching Kilox VM's built-in java.io.InputStream. */
public abstract class InputStream {
    public InputStream() {}
    public abstract int read() throws IOException;
    public int read(byte[] b) throws IOException { return 0; }
    public int read(byte[] b, int off, int len) throws IOException { return 0; }
    public long skip(long n) throws IOException { return 0; }
    public int available() throws IOException { return 0; }
    public void close() throws IOException {}
    public void mark(int readlimit) {}
    public void reset() throws IOException {}
    public boolean markSupported() { return false; }
}
