// SPDX-License-Identifier: GPL-3.0-only
package java.io;

// Compile-only CLDC 1.1 declarations.
public abstract class Writer {
    protected Object lock;

    protected Writer() {}
    protected Writer(Object lock) {}
    public abstract void close() throws IOException;
    public abstract void flush() throws IOException;
    public void write(char[] chars) throws IOException {}
    public abstract void write(char[] chars, int offset, int length) throws IOException;
    public void write(int value) throws IOException {}
    public void write(String value) throws IOException {}
    public void write(String value, int offset, int length) throws IOException {}
}
