// SPDX-License-Identifier: GPL-3.0-only
// Original behavior fixture; compiled against local API declarations that are not packaged.
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.io.Connection;
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.io.Connector;
import javax.microedition.io.HttpConnection;

public final class HttpGetProof {
    public static int phase;

    public static int observer() {
        return 0;
    }

    public static int readBody() throws IOException {
        String url = "http://example.test/data?x=1#local";
        Connection raw = Connector.open(url, Connector.READ);
        if (!(raw instanceof HttpConnection)) {
            return -1;
        }
        HttpConnection connection = (HttpConnection) raw;
        if (!url.equals(connection.getURL())
                || !"http".equals(connection.getProtocol())
                || !"example.test".equals(connection.getHost())
                || !"/data".equals(connection.getFile())
                || !"x=1".equals(connection.getQuery())
                || !"local".equals(connection.getRef())
                || connection.getPort() != 80
                || !HttpConnection.GET.equals(connection.getRequestMethod())) {
            return -2;
        }
        if (connection.getResponseCode() != HttpConnection.HTTP_OK
                || !"OK".equals(connection.getResponseMessage())
                || connection.getLength() != 5) {
            return -3;
        }
        InputStream input = connection.openInputStream();
        if (input.read() != 0x11) {
            return -4;
        }
        byte[] range = new byte[4];
        if (input.read(range, 1, 2) != 2 || range[0] != 0
                || (range[1] & 255) != 0x22 || (range[2] & 255) != 0x33) {
            return -5;
        }
        input.mark(4);
        connection.close();
        int next = input.read();
        input.reset();
        if (next != 0x44 || input.read() != 0x44 || input.read() != 0x55
                || input.read() != -1 || !input.markSupported()) {
            return -6;
        }
        input.close();
        try {
            input.read();
            return -7;
        } catch (IOException expected) {
            return 42;
        }
    }

    public static int checkpointedRead() throws IOException {
        Connection raw = Connector.open("http://example.test/checkpoint", Connector.READ_WRITE);
        HttpConnection connection = (HttpConnection) raw;
        InputStream input = connection.openInputStream();
        int first = input.read();
        phase = 1;
        int rest = input.read() + input.read() + input.read() + input.read();
        input.close();
        connection.close();
        return first + rest;
    }

    public static int readDataBody() throws IOException {
        HttpConnection connection = (HttpConnection) Connector.open("http://example.test/data");
        DataInputStream stream = connection.openDataInputStream();
        connection.close();
        if (stream.readInt() != 0x11223344 || stream.readUnsignedByte() != 0x55) return -1;
        try {
            stream.readUnsignedByte();
            return -2;
        } catch (EOFException expected) {
            stream.close();
            return 42;
        }
    }

    public static int setupDoesNotRequest() throws IOException {
        HttpConnection connection = (HttpConnection) Connector.open("http://example.test/setup");
        if (!"/setup".equals(connection.getFile())) {
            return -1;
        }
        connection.close();
        return 1;
    }

    public static int deniedWithoutTransport() {
        try {
            HttpConnection connection = (HttpConnection) Connector.open("http://example.test/deny");
            connection.getResponseCode();
            return -1;
        } catch (SecurityException expected) {
            return 1;
        } catch (IOException unexpected) {
            return -2;
        }
    }

    public static int rejectsOtherProtocols() {
        try {
            Connector.open("file:/private/resource");
            return -1;
        } catch (ConnectionNotFoundException expected) {
            return 1;
        } catch (IOException unexpected) {
            return -2;
        }
    }

    public static int rejectsWriteMode() {
        try {
            Connector.open("http://example.test/write", Connector.WRITE);
            return -1;
        } catch (IllegalArgumentException expected) {
            return 1;
        } catch (IOException unexpected) {
            return -2;
        }
    }
}
