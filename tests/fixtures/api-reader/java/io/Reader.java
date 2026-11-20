// SPDX-License-Identifier: GPL-3.0-only
package java.io;

// Compile-only CLDC 1.1 declarations.
public abstract class Reader {
    protected Object lock;

    protected Reader() {}
    protected Reader(Object lock) {}
    public abstract void close() throws IOException;
    public abstract int read(char[] dest, int offset, int length) throws IOException;
    public int read() throws IOException { return 0; }
    public int read(char[] dest) throws IOException { return 0; }
    public long skip(long amount) throws IOException { return 0; }
    public boolean ready() throws IOException { return false; }
    public boolean markSupported() { return false; }
    public void mark(int limit) throws IOException {}
    public void reset() throws IOException {}
}
