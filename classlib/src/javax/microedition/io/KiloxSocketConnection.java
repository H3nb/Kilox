// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Clean-room MIDP 2.0 SocketConnection backed by an optional host SocketTransport.
 */
class KiloxSocketConnection implements SocketConnection {
    private static final int MODE_READ = 1;
    private static final int MODE_WRITE = 2;
    private static final int MODE_READ_WRITE = 3;
    static final int IO_WOULD_BLOCK = -2;

    final long handle;
    private final int mode;
    private boolean closed;
    private boolean inputOpened;
    private boolean outputOpened;

    KiloxSocketConnection(long handle, int mode) {
        this.handle = handle;
        this.mode = mode;
    }

    static void validateMode(int mode) {
        if (mode != MODE_READ && mode != MODE_WRITE && mode != MODE_READ_WRITE) {
            throw new IllegalArgumentException("Invalid Connector mode");
        }
    }

    static long openHandle(String name, boolean timeouts) throws IOException {
        long handle = nativeOpen(name, timeouts);
        try {
            while (nativePollOpen(handle) == 0) {
                sleepShort();
            }
            return handle;
        } catch (IOException e) {
            try {
                nativeClose(handle);
            } catch (IOException ignored) {
            }
            throw e;
        } catch (RuntimeException e) {
            try {
                nativeClose(handle);
            } catch (IOException ignored) {
            }
            throw e;
        }
    }

    static void sleepShort() throws IOException {
        try {
            Thread.sleep(2);
        } catch (InterruptedException e) {
            throw new IOException("Interrupted");
        }
    }

    static SocketConnection open(String name, int mode, boolean timeouts) throws IOException {
        if (name == null) {
            throw new NullPointerException();
        }
        validateMode(mode);
        long handle = openHandle(name, timeouts);
        return new KiloxSocketConnection(handle, mode);
    }

    static InputStream openInputStreamStandalone(String name) throws IOException {
        KiloxSocketConnection conn = (KiloxSocketConnection) open(name, MODE_READ, false);
        conn.inputOpened = true;
        return new KiloxSocketInputStream(conn, conn.handle, true);
    }

    static OutputStream openOutputStreamStandalone(String name) throws IOException {
        KiloxSocketConnection conn = (KiloxSocketConnection) open(name, MODE_WRITE, false);
        conn.outputOpened = true;
        return new KiloxSocketOutputStream(conn, conn.handle, true);
    }

    boolean isOpen() {
        return !closed;
    }

    public InputStream openInputStream() throws IOException {
        ensureOpen();
        if (mode == MODE_WRITE) {
            throw new IOException("Connection is write-only");
        }
        if (inputOpened) {
            throw new IOException("InputStream already opened");
        }
        inputOpened = true;
        return new KiloxSocketInputStream(this, handle, false);
    }

    public DataInputStream openDataInputStream() throws IOException {
        return new DataInputStream(openInputStream());
    }

    public OutputStream openOutputStream() throws IOException {
        ensureOpen();
        if (mode == MODE_READ) {
            throw new IOException("Connection is read-only");
        }
        if (outputOpened) {
            throw new IOException("OutputStream already opened");
        }
        outputOpened = true;
        return new KiloxSocketOutputStream(this, handle, false);
    }

    public DataOutputStream openDataOutputStream() throws IOException {
        return new DataOutputStream(openOutputStream());
    }

    public void setSocketOption(byte option, int value)
        throws IllegalArgumentException, IOException {
        ensureOpen();
        nativeSetOption(handle, option, value);
    }

    public int getSocketOption(byte option) throws IllegalArgumentException, IOException {
        ensureOpen();
        return nativeGetOption(handle, option);
    }

    public String getLocalAddress() throws IOException {
        ensureOpen();
        return nativeGetLocalAddress(handle);
    }

    public int getLocalPort() throws IOException {
        ensureOpen();
        return nativeGetLocalPort(handle);
    }

    public String getAddress() throws IOException {
        ensureOpen();
        return nativeGetAddress(handle);
    }

    public int getPort() throws IOException {
        ensureOpen();
        return nativeGetPort(handle);
    }

    public void close() throws IOException {
        if (!closed) {
            closed = true;
            nativeClose(handle);
        }
    }

    void ensureOpen() throws IOException {
        if (closed) {
            throw new IOException("SocketConnection closed");
        }
    }

    static native long nativeOpen(String url, boolean timeouts) throws IOException;
    static native int nativePollOpen(long handle) throws IOException;
    static native int nativeRead(long handle, byte[] b, int off, int len) throws IOException;
    static native int nativeWrite(long handle, byte[] b, int off, int len) throws IOException;
    static native boolean nativeFlush(long handle) throws IOException;
    static native int nativeAvailable(long handle) throws IOException;
    static native void nativeShutdownInput(long handle) throws IOException;
    static native void nativeShutdownOutput(long handle) throws IOException;
    static native void nativeClose(long handle) throws IOException;
    static native void nativeSetOption(long handle, int option, int value) throws IOException;
    static native int nativeGetOption(long handle, int option) throws IOException;
    static native String nativeGetAddress(long handle) throws IOException;
    static native int nativeGetPort(long handle) throws IOException;
    static native String nativeGetLocalAddress(long handle) throws IOException;
    static native int nativeGetLocalPort(long handle) throws IOException;
    static native String nativeGetSecurityInfo(long handle) throws IOException;
}
