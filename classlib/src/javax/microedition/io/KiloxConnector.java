// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.io.file.KiloxFileConnection;

/**
 * Clean-room GCF Connector dispatch helper for file:// and socket:// URLs
 * (invoked on-demand by Kilox when Connector.open* receives a file: or socket: scheme).
 */
public final class KiloxConnector {
    private static final int READ_WRITE = 3;

    private KiloxConnector() {
    }

    public static Connection open(String name) throws IOException {
        return open(name, READ_WRITE, false);
    }

    public static Connection open(String name, int mode) throws IOException {
        return open(name, mode, false);
    }

    public static Connection open(String name, int mode, boolean timeouts) throws IOException {
        if (isHttpsScheme(name)) {
            return KiloxHttpsConnection.open(name, mode, timeouts);
        }
        if (isSslScheme(name)) {
            return KiloxSecureConnection.openSecure(name, mode, timeouts);
        }
        if (isSocketScheme(name)) {
            return KiloxSocketConnection.open(name, mode, timeouts);
        }
        return KiloxFileConnection.open(name, mode, timeouts);
    }

    public static InputStream openInputStream(String name) throws IOException {
        if (isHttpsScheme(name)) {
            return KiloxHttpsConnection.openInputStreamStandalone(name);
        }
        if (isSslScheme(name) || isSocketScheme(name)) {
            return KiloxSocketConnection.openInputStreamStandalone(name);
        }
        return KiloxFileConnection.openInputStreamStandalone(name);
    }

    public static DataInputStream openDataInputStream(String name) throws IOException {
        return new DataInputStream(openInputStream(name));
    }

    public static OutputStream openOutputStream(String name) throws IOException {
        if (isHttpsScheme(name)) {
            return KiloxHttpsConnection.openOutputStreamStandalone(name);
        }
        if (isSslScheme(name) || isSocketScheme(name)) {
            return KiloxSocketConnection.openOutputStreamStandalone(name);
        }
        return KiloxFileConnection.openOutputStreamStandalone(name);
    }

    public static DataOutputStream openDataOutputStream(String name) throws IOException {
        return new DataOutputStream(openOutputStream(name));
    }

    private static boolean isSslScheme(String name) {
        if (name == null || name.length() < 4) {
            return false;
        }
        return eqAsciiIgnoreCase(name.charAt(0), 's')
            && eqAsciiIgnoreCase(name.charAt(1), 's')
            && eqAsciiIgnoreCase(name.charAt(2), 'l')
            && name.charAt(3) == ':';
    }

    private static boolean isHttpsScheme(String name) {
        if (name == null || name.length() < 6) {
            return false;
        }
        return eqAsciiIgnoreCase(name.charAt(0), 'h')
            && eqAsciiIgnoreCase(name.charAt(1), 't')
            && eqAsciiIgnoreCase(name.charAt(2), 't')
            && eqAsciiIgnoreCase(name.charAt(3), 'p')
            && eqAsciiIgnoreCase(name.charAt(4), 's')
            && name.charAt(5) == ':';
    }

    private static boolean isSocketScheme(String name) {
        if (name == null || name.length() < 7) {
            return false;
        }
        return eqAsciiIgnoreCase(name.charAt(0), 's')
            && eqAsciiIgnoreCase(name.charAt(1), 'o')
            && eqAsciiIgnoreCase(name.charAt(2), 'c')
            && eqAsciiIgnoreCase(name.charAt(3), 'k')
            && eqAsciiIgnoreCase(name.charAt(4), 'e')
            && eqAsciiIgnoreCase(name.charAt(5), 't')
            && name.charAt(6) == ':';
    }

    private static boolean eqAsciiIgnoreCase(char ch, char lower) {
        return ch == lower || ch == (char) (lower - 32);
    }
}
