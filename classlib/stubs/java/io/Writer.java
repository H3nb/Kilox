// SPDX-License-Identifier: GPL-3.0-only
package java.io;

/** Compile-time stub matching Kilox VM's built-in java.io.Writer. */
public abstract class Writer {
    protected Object lock;
    protected Writer() { this.lock = this; }
    protected Writer(Object lock) { this.lock = lock; }
    public void write(int c) throws IOException {}
    public void write(char[] cbuf) throws IOException {}
    public abstract void write(char[] cbuf, int off, int len) throws IOException;
    public void write(String str) throws IOException {}
    public void write(String str, int off, int len) throws IOException {}
    public abstract void flush() throws IOException;
    public abstract void close() throws IOException;
}
