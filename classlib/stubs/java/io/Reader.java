// SPDX-License-Identifier: MPL-2.0
package java.io;

/** Compile-time declaration of Kilox's Reader base class. */
public abstract class Reader {
    protected Object lock;
    protected Reader() {}
    protected Reader(Object lock) { this.lock = lock; }
    public abstract int read(char[] dst, int offset, int length) throws IOException;
    public abstract void close() throws IOException;
}
