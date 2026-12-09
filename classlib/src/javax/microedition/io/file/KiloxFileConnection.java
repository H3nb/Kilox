// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Enumeration;
import java.util.Vector;

/**
 * Clean-room JSR-75 FileConnection implementation backed by Kilox's VirtualFileSystem.
 */
public final class KiloxFileConnection implements FileConnection {
    private static final int MODE_READ = 1;
    private static final int MODE_WRITE = 2;
    private static final int MODE_READ_WRITE = 3;
    private static final int MAX_OPEN_CONNECTIONS = 32;

    static final int STAT_EXISTS = 0;
    static final int STAT_IS_DIR = 1;
    static final int STAT_CAN_READ = 2;
    static final int STAT_CAN_WRITE = 3;
    static final int STAT_IS_HIDDEN = 4;
    static final int STAT_SIZE = 5;
    static final int STAT_LAST_MODIFIED = 6;
    static final int STAT_TOTAL_SIZE = 7;
    static final int STAT_AVAIL_SIZE = 8;
    static final int STAT_USED_SIZE = 9;

    private static final int PART_NAME = 0;
    private static final int PART_PATH = 1;
    private static final int PART_URL = 2;

    private static final int ATTR_READABLE = 0;
    private static final int ATTR_WRITABLE = 1;
    private static final int ATTR_HIDDEN = 2;

    private static int openCount = 0;

    private String currentUrl;
    private final int mode;
    private boolean open;
    private KiloxFileInputStream openInput;
    private KiloxFileOutputStream openOutput;

    private KiloxFileConnection(String canonicalUrl, int mode) {
        this.currentUrl = canonicalUrl;
        this.mode = mode;
        this.open = true;
    }

    public static FileConnection open(String url, int mode, boolean timeouts) throws IOException {
        if (url == null) {
            throw new IllegalArgumentException();
        }
        if (mode != MODE_READ && mode != MODE_WRITE && mode != MODE_READ_WRITE) {
            throw new IllegalArgumentException();
        }
        if (openCount >= MAX_OPEN_CONNECTIONS) {
            throw new IOException("Too many open file connections");
        }
        String canonical = nativeOpenCheck(url, mode);
        openCount++;
        return new KiloxFileConnection(canonical, mode);
    }

    public static InputStream openInputStreamStandalone(String url) throws IOException {
        KiloxFileConnection conn = (KiloxFileConnection) open(url, MODE_READ, false);
        try {
            return conn.openInputStreamInternal(true);
        } catch (IOException e) {
            conn.close();
            throw e;
        } catch (RuntimeException e) {
            conn.close();
            throw e;
        }
    }

    public static OutputStream openOutputStreamStandalone(String url) throws IOException {
        KiloxFileConnection conn = (KiloxFileConnection) open(url, MODE_WRITE, false);
        try {
            return conn.openOutputStreamInternal(0L, true);
        } catch (IOException e) {
            conn.close();
            throw e;
        } catch (RuntimeException e) {
            conn.close();
            throw e;
        }
    }

    public boolean isOpen() {
        return open;
    }

    public void close() throws IOException {
        if (!open) {
            return;
        }
        try {
            flushAndCloseStreams();
        } finally {
            open = false;
            if (openCount > 0) {
                openCount--;
            }
        }
    }

    public InputStream openInputStream() throws IOException {
        return openInputStreamInternal(false);
    }

    public DataInputStream openDataInputStream() throws IOException {
        return new DataInputStream(openInputStream());
    }

    public OutputStream openOutputStream() throws IOException {
        return openOutputStream(0L);
    }

    public DataOutputStream openDataOutputStream() throws IOException {
        return new DataOutputStream(openOutputStream());
    }

    public OutputStream openOutputStream(long byteOffset) throws IOException {
        return openOutputStreamInternal(byteOffset, false);
    }

    public long totalSize() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_TOTAL_SIZE);
    }

    public long availableSize() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_AVAIL_SIZE);
    }

    public long usedSize() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_USED_SIZE);
    }

    public long directorySize(boolean includeSubDirs) throws IOException {
        requireOpen();
        requireReadMode();
        return nativeDirectorySize(currentUrl, includeSubDirs);
    }

    public long fileSize() throws IOException {
        requireOpen();
        requireReadMode();
        if (nativeStatLong(currentUrl, STAT_IS_DIR) == 1L) {
            throw new IOException("Target is a directory");
        }
        return nativeStatLong(currentUrl, STAT_SIZE);
    }

    public boolean canRead() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_CAN_READ) == 1L;
    }

    public boolean canWrite() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_CAN_WRITE) == 1L;
    }

    public boolean isHidden() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_IS_HIDDEN) == 1L;
    }

    public void setReadable(boolean readable) throws IOException {
        requireOpen();
        requireWriteMode();
        nativeSetAttr(currentUrl, ATTR_READABLE, readable);
    }

    public void setWritable(boolean writable) throws IOException {
        requireOpen();
        requireWriteMode();
        nativeSetAttr(currentUrl, ATTR_WRITABLE, writable);
    }

    public void setHidden(boolean hidden) throws IOException {
        requireOpen();
        requireWriteMode();
        nativeSetAttr(currentUrl, ATTR_HIDDEN, hidden);
    }

    public Enumeration list() throws IOException {
        return list("*", false);
    }

    public Enumeration list(String filter, boolean includeHidden) throws IOException {
        requireOpen();
        requireReadMode();
        if (filter == null) {
            throw new NullPointerException();
        }
        String[] entries = nativeList(currentUrl, filter, includeHidden);
        Vector list = new Vector(entries != null ? entries.length : 0);
        if (entries != null) {
            for (int i = 0; i < entries.length; i++) {
                if (entries[i] != null) {
                    list.addElement(entries[i]);
                }
            }
        }
        return list.elements();
    }

    public void create() throws IOException {
        requireOpen();
        requireWriteMode();
        nativeCreateFile(currentUrl);
    }

    public void mkdir() throws IOException {
        requireOpen();
        requireWriteMode();
        nativeMkdir(currentUrl);
    }

    public boolean exists() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_EXISTS) == 1L;
    }

    public boolean isDirectory() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_IS_DIR) == 1L;
    }

    public void delete() throws IOException {
        requireOpen();
        requireWriteMode();
        flushAndCloseStreams();
        nativeDelete(currentUrl);
    }

    public void rename(String newName) throws IOException {
        requireOpen();
        requireWriteMode();
        if (newName == null) {
            throw new NullPointerException();
        }
        flushAndCloseStreams();
        currentUrl = nativeRename(currentUrl, newName);
    }

    public void truncate(long byteOffset) throws IOException {
        requireOpen();
        requireWriteMode();
        if (byteOffset < 0L) {
            throw new IllegalArgumentException();
        }
        if (openOutput != null) {
            openOutput.flush();
        }
        nativeTruncate(currentUrl, byteOffset);
    }

    public void setFileConnection(String fileName) throws IOException {
        requireOpen();
        if (fileName == null) {
            throw new NullPointerException();
        }
        flushAndCloseStreams();
        currentUrl = nativeSetFileConnection(currentUrl, fileName, mode);
    }

    public String getName() {
        return nativePathPart(currentUrl, PART_NAME);
    }

    public String getPath() {
        return nativePathPart(currentUrl, PART_PATH);
    }

    public String getURL() {
        return nativePathPart(currentUrl, PART_URL);
    }

    public long lastModified() {
        requireOpen();
        requireReadMode();
        return nativeStatLong(currentUrl, STAT_LAST_MODIFIED);
    }

    void onInputClosed(KiloxFileInputStream stream) {
        if (openInput == stream) {
            openInput = null;
        }
    }

    void onOutputClosed(KiloxFileOutputStream stream) {
        if (openOutput == stream) {
            openOutput = null;
        }
    }

    private InputStream openInputStreamInternal(boolean closeOwner) throws IOException {
        if (!open) {
            throw new IOException("Connection closed");
        }
        requireReadMode();
        if (openInput != null) {
            throw new IOException("InputStream already open");
        }
        nativeValidateStream(currentUrl, false);
        KiloxFileInputStream stream = new KiloxFileInputStream(this, currentUrl, closeOwner);
        openInput = stream;
        return stream;
    }

    private OutputStream openOutputStreamInternal(long byteOffset, boolean closeOwner)
        throws IOException {
        if (!open) {
            throw new IOException("Connection closed");
        }
        requireWriteMode();
        if (byteOffset < 0L) {
            throw new IllegalArgumentException();
        }
        if (openOutput != null) {
            throw new IOException("OutputStream already open");
        }
        long clamped = nativeValidateStream(currentUrl, true);
        long startOffset = byteOffset < clamped ? byteOffset : clamped;
        KiloxFileOutputStream stream = new KiloxFileOutputStream(
            this,
            currentUrl,
            startOffset,
            closeOwner
        );
        openOutput = stream;
        return stream;
    }

    private void flushAndCloseStreams() throws IOException {
        KiloxFileInputStream in = openInput;
        openInput = null;
        if (in != null) {
            in.forceClose();
        }
        KiloxFileOutputStream out = openOutput;
        openOutput = null;
        if (out != null) {
            out.flushAndForceClose();
        }
    }

    private void requireOpen() {
        if (!open) {
            throw new ConnectionClosedException();
        }
    }

    private void requireReadMode() {
        if (mode == MODE_WRITE) {
            throw new IllegalModeException();
        }
    }

    private void requireWriteMode() {
        if (mode == MODE_READ) {
            throw new IllegalModeException();
        }
    }

    private static native String nativeOpenCheck(String url, int mode) throws IOException;

    private static native long nativeValidateStream(String url, boolean write) throws IOException;

    static native long nativeStatLong(String url, int kind);

    private static native long nativeDirectorySize(String url, boolean includeSubDirs)
        throws IOException;

    private static native String[] nativeList(String url, String filter, boolean includeHidden)
        throws IOException;

    private static native void nativeCreateFile(String url) throws IOException;

    private static native void nativeMkdir(String url) throws IOException;

    private static native void nativeDelete(String url) throws IOException;

    private static native String nativeRename(String url, String newName) throws IOException;

    private static native void nativeTruncate(String url, long byteOffset) throws IOException;

    private static native void nativeSetAttr(String url, int attr, boolean value)
        throws IOException;

    private static native String nativeSetFileConnection(String url, String fileName, int mode)
        throws IOException;

    private static native String nativePathPart(String url, int part);

    static native int nativeReadAt(String url, long offset, byte[] dst, int off, int len)
        throws IOException;

    static native int nativeWriteAt(String url, long offset, byte[] src, int off, int len)
        throws IOException;

    static native void nativeSync(String url) throws IOException;
}
