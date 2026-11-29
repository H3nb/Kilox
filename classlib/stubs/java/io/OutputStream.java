// SPDX-License-Identifier: GPL-3.0-only
package java.io;

/** Compile-time stub matching Kilox VM's built-in java.io.OutputStream. */
public abstract class OutputStream {
    public OutputStream() {}
    public abstract void write(int b) throws IOException;
    public void write(byte[] b) throws IOException {}
    public void write(byte[] b, int off, int len) throws IOException {}
    public void flush() throws IOException {}
    public void close() throws IOException {}
}
