// SPDX-License-Identifier: GPL-3.0-only
package net;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.io.Connector;
import javax.microedition.io.HttpConnection;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room JSR-118 HttpConnection POST, request/response headers, and state
 * transition probe.
 */
public final class HttpPostHeadersProbe extends MIDlet {
    public static int phase;
    public static int defaultDenyOk;
    public static int postAndHeadersOk;
    public static int headAndShorthandOk;
    public static int stateGuardsOk;
    public static int snapshotPostOk;

    private static HttpConnection checkpointConn;
    private static OutputStream checkpointOut;

    protected void startApp() {
        String mode = getAppProperty("Probe-Mode");
        if ("default-deny".equals(mode)) {
            runDefaultDeny();
        } else if ("snapshot-post".equals(mode)) {
            runSnapshotPost();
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
        if (checkPermission("javax.microedition.io.Connector.http") != 0) {
            ok = -1;
        }
        try {
            HttpConnection hc = (HttpConnection) Connector.open("http://api.test/post");
            hc.setRequestMethod(HttpConnection.POST);
            OutputStream os = hc.openOutputStream();
            os.write(65);
            os.close();
            ok = -2;
        } catch (SecurityException expected) {
            // Expected default-deny when no HttpTransport is attached.
        } catch (IOException unexpected) {
            ok = -3;
        }
        try {
            HttpConnection hc = (HttpConnection) Connector.open("http://api.test/type");
            hc.getType();
            ok = -4;
        } catch (SecurityException expected) {
            // getType() must transition Setup -> Connected and hit default-deny.
        } catch (IOException unexpected) {
            ok = -5;
        }
        defaultDenyOk = ok;
    }

    private void runFullSuite() {
        postAndHeadersOk = checkPostAndHeaders();
        headAndShorthandOk = checkHeadAndShorthands();
        stateGuardsOk = checkStateGuards();
    }

    private int checkPostAndHeaders() {
        if (checkPermission("javax.microedition.io.Connector.http") != 1) {
            return -1;
        }
        HttpConnection hc = null;
        DataOutputStream dos = null;
        InputStream is = null;
        try {
            hc = (HttpConnection) Connector.open("http://api.test/submit?v=2#frag");
            hc.setRequestMethod(HttpConnection.POST);
            if (!HttpConnection.POST.equals(hc.getRequestMethod())) {
                return -2;
            }
            hc.setRequestProperty("X-Token", "first");
            hc.setRequestProperty("x-token", "second");
            hc.setRequestProperty("X-Drop", "temp");
            hc.setRequestProperty("x-drop", null);
            hc.setRequestProperty("Content-Type", "application/octet-stream");
            if (!"second".equals(hc.getRequestProperty("X-TOKEN"))
                    || hc.getRequestProperty("X-Drop") != null
                    || hc.getRequestProperty(null) != null) {
                return -3;
            }
            dos = hc.openDataOutputStream();
            dos.writeUTF("hi");
            dos.flush();
            dos.writeInt(0x01020304);
            // Opening response before closing dos must flush/send buffered body,
            // and finally { dos.close(); } must succeed cleanly afterwards.
            int code = hc.getResponseCode();
            if (code != 201 || !"Created".equals(hc.getResponseMessage())) {
                return -4;
            }
            if (!"application/json; charset=utf-8".equals(hc.getType())
                    || !"gzip".equals(hc.getEncoding())
                    || hc.getLength() != 9L) {
                return -5;
            }
            if (!"b=2".equals(hc.getHeaderField("set-cookie"))
                    || !"Content-Type".equals(hc.getHeaderFieldKey(0))
                    || !"application/json; charset=utf-8".equals(hc.getHeaderField(0))
                    || hc.getHeaderFieldKey(-1) != null
                    || hc.getHeaderField(99) != null) {
                return -6;
            }
            if (hc.getHeaderFieldInt("X-Rate-Limit", -1) != 120
                    || hc.getHeaderFieldInt("X-Bad-Int", 77) != 77
                    || hc.getHeaderFieldInt("X-Missing", 55) != 55) {
                return -7;
            }
            // Sun, 06 Nov 1994 08:49:37 GMT == 784111777000L
            long expectedDate = 784111777000L;
            if (hc.getDate() != expectedDate
                    || hc.getLastModified() != expectedDate
                    || hc.getExpiration() != expectedDate
                    || hc.getHeaderFieldDate("X-Missing-Date", 1234L) != 1234L
                    || hc.getHeaderFieldDate("X-Bad-Date", 5678L) != 5678L) {
                return -8;
            }
            // Write after Connected must fail with IOException.
            try {
                dos.write(99);
                return -9;
            } catch (IOException expected) {
                // OK
            }
            is = hc.openInputStream();
            byte[] buf = new byte[16];
            int n = is.read(buf, 0, buf.length);
            if (n != 9 || buf[0] != (byte) '{' || buf[7] != (byte) '}' || buf[8] != (byte) '\n') {
                return -10;
            }
            return 1;
        } catch (IOException e) {
            return -99;
        } finally {
            try {
                if (is != null) {
                    is.close();
                }
            } catch (IOException ignored) {
            }
            try {
                if (dos != null) {
                    dos.close();
                }
            } catch (IOException e) {
                return -11;
            }
            try {
                if (hc != null) {
                    hc.close();
                }
            } catch (IOException ignored) {
            }
            // getRequestProperty & getRequestMethod remain readable after close.
            if (hc != null && (!"second".equals(hc.getRequestProperty("x-token"))
                    || !HttpConnection.POST.equals(hc.getRequestMethod()))) {
                return -12;
            }
        }
    }

    private int checkHeadAndShorthands() {
        try {
            HttpConnection head = (HttpConnection) Connector.open("http://api.test/head");
            head.setRequestMethod(HttpConnection.HEAD);
            try {
                head.openOutputStream();
                return -1;
            } catch (IOException expected) {
                // HEAD cannot open an output stream.
            }
            if (head.getResponseCode() != 200 || head.getLength() != 4096L) {
                return -2;
            }
            head.close();

            HttpConnection headNoLen = (HttpConnection) Connector.open("http://api.test/head-nolen");
            headNoLen.setRequestMethod(HttpConnection.HEAD);
            if (headNoLen.getResponseCode() != 204 || headNoLen.getLength() != -1L) {
                return -3;
            }
            headNoLen.close();

            OutputStream directOut = Connector.openOutputStream("http://api.test/direct-post");
            directOut.write(new byte[] { 10, 20, 30 });
            directOut.close();

            DataOutputStream directData = Connector.openDataOutputStream("http://api.test/direct-data");
            directData.writeShort(0x1234);
            directData.close();
            return 1;
        } catch (IOException e) {
            return -99;
        }
    }

    private int checkStateGuards() {
        try {
            HttpConnection hc = (HttpConnection) Connector.open("http://api.test/guards");
            try {
                hc.setRequestMethod(null);
                return -1;
            } catch (NullPointerException expected) {
            }
            try {
                hc.setRequestMethod("PUT");
                return -2;
            } catch (IOException expected) {
            }
            try {
                hc.setRequestProperty(null, "v");
                return -3;
            } catch (NullPointerException expected) {
            }
            try {
                hc.setRequestProperty("Bad\r\nHeader", "v");
                return -4;
            } catch (IOException expected) {
            }
            try {
                hc.setRequestProperty("X-Test", "bad\nval");
                return -5;
            } catch (IOException expected) {
            }

            hc.setRequestMethod(HttpConnection.POST);
            OutputStream os = hc.openOutputStream();
            try {
                hc.setRequestMethod(HttpConnection.GET);
                return -6;
            } catch (IOException expected) {
            }
            try {
                hc.setRequestProperty("X-Late", "1");
                return -7;
            } catch (IOException expected) {
            }
            try {
                hc.openOutputStream();
                return -8;
            } catch (IOException expected) {
            }
            os.close();
            hc.close();
            try {
                hc.getResponseCode();
                return -9;
            } catch (IOException expected) {
            }
            try {
                hc.getType();
                return -11;
            } catch (Exception expected) {
            }

            HttpConnection ro = (HttpConnection) Connector.open("http://api.test/ro", Connector.READ);
            try {
                ro.openOutputStream();
                return -10;
            } catch (IOException expected) {
            }
            ro.close();
            return 1;
        } catch (IOException e) {
            return -99;
        }
    }

    private void runSnapshotPost() {
        try {
            checkpointConn = (HttpConnection) Connector.open("http://api.test/snap-post");
            checkpointConn.setRequestMethod(HttpConnection.POST);
            checkpointConn.setRequestProperty("X-Snap", "yes");
            checkpointOut = checkpointConn.openOutputStream();
            checkpointOut.write(new byte[] { 1, 2, 3 });
            phase = 1;
            // Busy-yield loop so host can capture snapshot at phase == 1.
            int spin = 0;
            for (int i = 0; i < 200; i++) {
                spin += i;
            }
            if (spin < 0) {
                return;
            }
            checkpointOut.write(new byte[] { 4, 5 });
            checkpointOut.close();
            int code = checkpointConn.getResponseCode();
            String echo = checkpointConn.getHeaderField("X-Echo");
            checkpointConn.close();
            snapshotPostOk = (code == 200 && "ok".equals(echo)) ? 1 : -2;
        } catch (IOException e) {
            snapshotPostOk = -1;
        }
    }
}
