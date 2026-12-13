// SPDX-License-Identifier: GPL-3.0-only
package net;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.io.Connection;
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.io.Connector;
import javax.microedition.io.SocketConnection;
import javax.microedition.io.StreamConnection;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room JSR-118 SocketConnection / StreamConnection probe covering
 * default-deny, URL validation, socket options, duplex I/O, half-close,
 * shorthands, and HTTPS non-support.
 */
public final class SocketConnectionProbe extends MIDlet {
    public static int defaultDenyOk;
    public static int socketDuplexOk;
    public static int optionsAndUrlsOk;
    public static int modesAndShorthandsOk;

    protected void startApp() {
        String mode = getAppProperty("Probe-Mode");
        if ("default-deny".equals(mode)) {
            runDefaultDeny();
        } else {
            runFullSuite();
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }

    private void runDefaultDeny() {
        int ok = 1;
        if (checkPermission("javax.microedition.io.Connector.socket") != 0) {
            ok = -1;
        }
        if (checkPermission("javax.microedition.io.Connector.https") != 0) {
            ok = -2;
        }
        try {
            Connector.open("socket://echo.test:7000");
            ok = -3;
        } catch (SecurityException expected) {
            // Default-deny when no SocketTransport is attached.
        } catch (IOException unexpected) {
            ok = -4;
        }
        try {
            Connector.open("https://example.test/");
            ok = -5;
        } catch (ConnectionNotFoundException expected) {
            // HTTPS remains honestly unsupported without a TLS crate.
        } catch (IOException unexpected) {
            ok = -6;
        }
        defaultDenyOk = ok;
    }

    private void runFullSuite() {
        socketDuplexOk = checkDuplex();
        optionsAndUrlsOk = checkOptionsAndUrls();
        modesAndShorthandsOk = checkModesAndShorthands();
    }

    private int checkDuplex() {
        if (checkPermission("javax.microedition.io.Connector.socket") != 1) {
            return -1;
        }
        try {
            Connection raw = Connector.open("socket://echo.test:7000");
            if (!(raw instanceof SocketConnection) || !(raw instanceof StreamConnection)) {
                return -2;
            }
            SocketConnection sc = (SocketConnection) raw;
            if (!"10.0.0.7".equals(sc.getAddress())
                    || sc.getPort() != 7000
                    || !"127.0.0.1".equals(sc.getLocalAddress())
                    || sc.getLocalPort() != 45001) {
                return -3;
            }
            DataOutputStream dos = sc.openDataOutputStream();
            DataInputStream dis = sc.openDataInputStream();
            dos.writeUTF("ping");
            dos.writeInt(0x11223344);
            dos.flush();
            // Half-close outbound side while keeping inbound side readable.
            dos.close();
            try {
                dos.write(1);
                return -4;
            } catch (IOException expected) {
            }
            try {
                sc.openOutputStream();
                return -5;
            } catch (IOException expected) {
            }
            if (dis.available() <= 0) {
                return -6;
            }
            if (!"ping".equals(dis.readUTF()) || dis.readInt() != 0x11223344) {
                return -7;
            }
            if (dis.read() != -1) {
                return -8;
            }
            dis.close();
            try {
                dis.read();
                return -9;
            } catch (IOException expected) {
            }
            try {
                sc.openInputStream();
                return -10;
            } catch (IOException expected) {
            }
            sc.close();
            sc.close(); // idempotent
            try {
                sc.getAddress();
                return -11;
            } catch (IOException expected) {
            }
            return 1;
        } catch (IOException e) {
            return -99;
        }
    }

    private int checkOptionsAndUrls() {
        try {
            SocketConnection sc = (SocketConnection) Connector.open("socket://echo.test:7001");
            sc.setSocketOption(SocketConnection.DELAY, 0);
            sc.setSocketOption(SocketConnection.LINGER, 5);
            sc.setSocketOption(SocketConnection.KEEPALIVE, 1);
            sc.setSocketOption(SocketConnection.RCVBUF, 8192);
            sc.setSocketOption(SocketConnection.SNDBUF, 4096);
            if (sc.getSocketOption(SocketConnection.DELAY) != 0
                    || sc.getSocketOption(SocketConnection.LINGER) != 5
                    || sc.getSocketOption(SocketConnection.KEEPALIVE) != 1
                    || sc.getSocketOption(SocketConnection.RCVBUF) != 8192
                    || sc.getSocketOption(SocketConnection.SNDBUF) != -1) {
                return -1;
            }
            try {
                sc.setSocketOption((byte) 9, 1);
                return -2;
            } catch (IllegalArgumentException expected) {
            }
            try {
                sc.setSocketOption(SocketConnection.LINGER, -1);
                return -3;
            } catch (IllegalArgumentException expected) {
            }
            try {
                sc.setSocketOption(SocketConnection.RCVBUF, 0);
                return -4;
            } catch (IllegalArgumentException expected) {
            }
            sc.close();
            try {
                sc.getSocketOption(SocketConnection.DELAY);
                return -5;
            } catch (IOException expected) {
            }

            // Server socket syntax (empty host) is unsupported -> ConnectionNotFoundException.
            try {
                Connector.open("socket://:8080");
                return -6;
            } catch (ConnectionNotFoundException expected) {
            }

            String[] badUrls = new String[] {
                "socket://echo.test",
                "socket://echo.test:0",
                "socket://echo.test:70000",
                "socket://echo.test:80/path",
                "socket://user@echo.test:80",
                "socket://[not-ipv6]:80"
            };
            for (int i = 0; i < badUrls.length; i++) {
                try {
                    Connector.open(badUrls[i]);
                    return -10 - i;
                } catch (IllegalArgumentException expected) {
                }
            }
            return 1;
        } catch (IOException e) {
            return -99;
        }
    }

    private int checkModesAndShorthands() {
        try {
            SocketConnection ro = (SocketConnection) Connector.open("socket://echo.test:7002", Connector.READ);
            try {
                ro.openOutputStream();
                return -1;
            } catch (IOException expected) {
            }
            ro.close();

            SocketConnection wo = (SocketConnection) Connector.open("socket://echo.test:7003", Connector.WRITE);
            try {
                wo.openInputStream();
                return -2;
            } catch (IOException expected) {
            }
            wo.close();

            OutputStream directOut = Connector.openOutputStream("socket://echo.test:7004");
            directOut.write(new byte[] { 7, 8, 9 });
            directOut.close();

            InputStream directIn = Connector.openInputStream("socket://echo.test:7005");
            int first = directIn.read();
            directIn.close();
            if (first != 0x5A) {
                return -3;
            }
            return 1;
        } catch (IOException e) {
            return -99;
        }
    }
}
