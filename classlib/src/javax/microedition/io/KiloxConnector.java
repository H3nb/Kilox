// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.io.file.KiloxFileConnection;

/**
 * Clean-room GCF Connector dispatch helper for file:// URLs (invoked on-demand
 * by Kilox when Connector.open* receives a file: scheme).
 */
public final class KiloxConnector {
    private static final int READ_WRITE = 3;

    private KiloxConnector() {
    }

    public static Connection open(String name) throws IOException {
        return KiloxFileConnection.open(name, READ_WRITE, false);
    }

    public static Connection open(String name, int mode) throws IOException {
        return KiloxFileConnection.open(name, mode, false);
    }

    public static Connection open(String name, int mode, boolean timeouts) throws IOException {
        return KiloxFileConnection.open(name, mode, timeouts);
    }

    public static InputStream openInputStream(String name) throws IOException {
        return KiloxFileConnection.openInputStreamStandalone(name);
    }

    public static DataInputStream openDataInputStream(String name) throws IOException {
        return new DataInputStream(KiloxFileConnection.openInputStreamStandalone(name));
    }

    public static OutputStream openOutputStream(String name) throws IOException {
        return KiloxFileConnection.openOutputStreamStandalone(name);
    }

    public static DataOutputStream openDataOutputStream(String name) throws IOException {
        return new DataOutputStream(KiloxFileConnection.openOutputStreamStandalone(name));
    }
}
