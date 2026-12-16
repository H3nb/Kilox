// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Vector;

/**
 * Clean-room MIDP 2.0 HttpsConnection (`https://`) backed by host HttpTransport TLS.
 */
final class KiloxHttpsConnection implements HttpsConnection {
    private static final int MODE_READ = 1;
    private static final int MODE_WRITE = 2;
    private static final int MODE_READ_WRITE = 3;

    private static final int STATE_SETUP = 0;
    private static final int STATE_CONNECTED = 1;
    private static final int STATE_CLOSED = 2;

    private final String url;
    private final String requestUrl;
    private final String host;
    private final int port;
    private final String file;
    private final String query;
    private final String ref;
    private final int mode;

    private int state = STATE_SETUP;
    private long pendingHandle;
    private String requestMethod = HttpConnection.GET;
    private final Vector reqKeys = new Vector();
    private final Vector reqVals = new Vector();
    private ByteArrayOutputStream requestBody;
    private boolean outputOpened;
    private boolean inputOpened;

    private int responseCode = -1;
    private String responseMessage;
    private String[] respKeys = new String[0];
    private String[] respVals = new String[0];
    private SecurityInfo securityInfo;
    private byte[] responseBody = new byte[0];

    private KiloxHttpsConnection(
        String url,
        String requestUrl,
        String host,
        int port,
        String file,
        String query,
        String ref,
        int mode
    ) {
        this.url = url;
        this.requestUrl = requestUrl;
        this.host = host;
        this.port = port;
        this.file = file;
        this.query = query;
        this.ref = ref;
        this.mode = mode;
    }

    static HttpsConnection open(String name, int mode, boolean timeouts) throws IOException {
        if (name == null) {
            throw new NullPointerException();
        }
        if (mode != MODE_READ && mode != MODE_WRITE && mode != MODE_READ_WRITE) {
            throw new IllegalArgumentException("Invalid Connector mode");
        }
        KiloxHttpsConnection conn = parseUrl(name, mode);
        nativeCheckOpen(conn.requestUrl);
        return conn;
    }

    static InputStream openInputStreamStandalone(String name) throws IOException {
        HttpsConnection conn = open(name, MODE_READ, false);
        return conn.openInputStream();
    }

    static OutputStream openOutputStreamStandalone(String name) throws IOException {
        HttpsConnection conn = open(name, MODE_WRITE, false);
        return conn.openOutputStream();
    }

    public String getURL() {
        return url;
    }

    public String getProtocol() {
        return "https";
    }

    public String getHost() {
        return host;
    }

    public String getFile() {
        return file;
    }

    public String getRef() {
        return ref;
    }

    public String getQuery() {
        return query;
    }

    public int getPort() {
        return port;
    }

    public String getRequestMethod() {
        return requestMethod;
    }

    public void setRequestMethod(String method) throws IOException {
        ensureSetup();
        if (method == null) {
            throw new NullPointerException();
        }
        if (!HttpConnection.GET.equals(method)
            && !HttpConnection.HEAD.equals(method)
            && !HttpConnection.POST.equals(method)) {
            throw new IOException("Unsupported HTTP method");
        }
        requestMethod = method;
    }

    public String getRequestProperty(String key) {
        if (key == null) {
            return null;
        }
        for (int i = 0; i < reqKeys.size(); i++) {
            String k = (String) reqKeys.elementAt(i);
            if (equalsIgnoreCaseAscii(k, key)) {
                return (String) reqVals.elementAt(i);
            }
        }
        return null;
    }

    public void setRequestProperty(String key, String value) throws IOException {
        ensureSetup();
        if (key == null) {
            return;
        }
        if (indexOfChar(key, '\r') >= 0
            || indexOfChar(key, '\n') >= 0
            || indexOfChar(key, '\t') >= 0) {
            throw new IllegalArgumentException("Invalid header key");
        }
        if (value != null && (indexOfChar(value, '\r') >= 0 || indexOfChar(value, '\n') >= 0)) {
            throw new IllegalArgumentException("Invalid header value");
        }
        for (int i = 0; i < reqKeys.size(); i++) {
            String k = (String) reqKeys.elementAt(i);
            if (equalsIgnoreCaseAscii(k, key)) {
                if (value == null) {
                    reqKeys.removeElementAt(i);
                    reqVals.removeElementAt(i);
                } else {
                    reqVals.setElementAt(value, i);
                }
                return;
            }
        }
        if (value != null) {
            reqKeys.addElement(key);
            reqVals.addElement(value);
        }
    }

    public int getResponseCode() throws IOException {
        ensureConnected();
        return responseCode;
    }

    public String getResponseMessage() throws IOException {
        ensureConnected();
        return responseMessage;
    }

    public long getExpiration() throws IOException {
        return getHeaderFieldDate("expires", 0L);
    }

    public long getDate() throws IOException {
        return getHeaderFieldDate("date", 0L);
    }

    public long getLastModified() throws IOException {
        return getHeaderFieldDate("last-modified", 0L);
    }

    public String getHeaderField(String name) throws IOException {
        ensureConnected();
        if (name == null) {
            return null;
        }
        for (int i = respKeys.length - 1; i >= 0; i--) {
            if (equalsIgnoreCaseAscii(respKeys[i], name)) {
                return respVals[i];
            }
        }
        return null;
    }

    public int getHeaderFieldInt(String name, int def) throws IOException {
        String value = getHeaderField(name);
        if (value == null) {
            return def;
        }
        try {
            return Integer.parseInt(trimAscii(value));
        } catch (NumberFormatException e) {
            return def;
        }
    }

    public long getHeaderFieldDate(String name, long def) throws IOException {
        ensureConnected();
        return def;
    }

    public String getHeaderField(int n) throws IOException {
        ensureConnected();
        if (n < 0 || n >= respVals.length) {
            return null;
        }
        return respVals[n];
    }

    public String getHeaderFieldKey(int n) throws IOException {
        ensureConnected();
        if (n < 0 || n >= respKeys.length) {
            return null;
        }
        return respKeys[n];
    }

    public String getType() {
        try {
            return getHeaderField("content-type");
        } catch (IOException e) {
            return null;
        }
    }

    public String getEncoding() {
        try {
            return getHeaderField("content-encoding");
        } catch (IOException e) {
            return null;
        }
    }

    public long getLength() {
        try {
            String cl = getHeaderField("content-length");
            if (cl != null) {
                return (long) Integer.parseInt(trimAscii(cl));
            }
            if (state == STATE_CONNECTED) {
                return responseBody.length;
            }
            return -1L;
        } catch (Exception e) {
            return -1L;
        }
    }

    public SecurityInfo getSecurityInfo() throws IOException {
        ensureConnected();
        if (securityInfo == null) {
            throw new IOException("TLS security info unavailable");
        }
        return securityInfo;
    }

    public InputStream openInputStream() throws IOException {
        if (state == STATE_CLOSED) {
            throw new IOException("Connection closed");
        }
        if (mode == MODE_WRITE) {
            throw new IOException("Connection is write-only");
        }
        if (inputOpened) {
            throw new IOException("InputStream already opened");
        }
        ensureConnected();
        inputOpened = true;
        return new ByteArrayInputStream(responseBody);
    }

    public DataInputStream openDataInputStream() throws IOException {
        return new DataInputStream(openInputStream());
    }

    public OutputStream openOutputStream() throws IOException {
        ensureSetup();
        if (mode == MODE_READ) {
            throw new IOException("Connection is read-only");
        }
        if (outputOpened) {
            throw new IOException("OutputStream already opened");
        }
        outputOpened = true;
        requestBody = new ByteArrayOutputStream();
        return requestBody;
    }

    public DataOutputStream openDataOutputStream() throws IOException {
        return new DataOutputStream(openOutputStream());
    }

    public void close() throws IOException {
        state = STATE_CLOSED;
        if (pendingHandle != 0L) {
            long h = pendingHandle;
            pendingHandle = 0L;
            nativeCancel(h);
        }
        requestBody = null;
        responseBody = new byte[0];
    }

    private void ensureSetup() throws IOException {
        if (state != STATE_SETUP) {
            throw new IOException("Connection is not in Setup state");
        }
    }

    private void ensureConnected() throws IOException {
        if (state == STATE_CLOSED) {
            throw new IOException("Connection closed");
        }
        if (state == STATE_CONNECTED) {
            return;
        }
        StringBuffer headerBuf = new StringBuffer();
        for (int i = 0; i < reqKeys.size(); i++) {
            headerBuf.append((String) reqKeys.elementAt(i));
            headerBuf.append('\t');
            headerBuf.append((String) reqVals.elementAt(i));
            headerBuf.append('\n');
        }
        byte[] bodyBytes = requestBody != null ? requestBody.toByteArray() : null;
        int bodyLen = bodyBytes != null ? bodyBytes.length : 0;
        String headersStr = headerBuf.toString();
        long handle = nativeStart(requestMethod, requestUrl, headersStr, bodyBytes, bodyLen);
        byte[] envelope;
        if (handle == 0L) {
            envelope = nativePerform(requestMethod, requestUrl, headersStr, bodyBytes, bodyLen);
        } else {
            pendingHandle = handle;
            try {
                while (true) {
                    if (state == STATE_CLOSED) {
                        throw new IOException("Connection closed");
                    }
                    envelope = nativePoll(handle);
                    if (envelope != null) {
                        break;
                    }
                    try {
                        Thread.sleep(2);
                    } catch (InterruptedException e) {
                        throw new IOException("Interrupted");
                    }
                }
            } finally {
                if (pendingHandle == handle) {
                    pendingHandle = 0L;
                    if (state == STATE_CLOSED) {
                        nativeCancel(handle);
                    }
                }
            }
        }
        decodeEnvelope(envelope);
        state = STATE_CONNECTED;
    }

    private void decodeEnvelope(byte[] data) throws IOException {
        int[] off = new int[] { 0 };
        responseCode = readInt(data, off);
        String msg = readUtf8(data, off);
        responseMessage = msg.length() > 0 ? msg : null;

        int headerCount = readInt(data, off);
        if (headerCount < 0 || headerCount > 256) {
            throw new IOException("Corrupt HTTPS response headers");
        }
        respKeys = new String[headerCount];
        respVals = new String[headerCount];
        for (int i = 0; i < headerCount; i++) {
            respKeys[i] = readUtf8(data, off);
            respVals[i] = readUtf8(data, off);
        }

        if (off[0] >= data.length) {
            throw new IOException("Truncated HTTPS envelope");
        }
        int hasSec = data[off[0]++] & 0xff;
        if (hasSec != 0) {
            String proto = readUtf8(data, off);
            String ver = readUtf8(data, off);
            String cipher = readUtf8(data, off);
            securityInfo = new KiloxSecurityInfo(proto, ver, cipher);
        }

        int bodyLen = readInt(data, off);
        if (bodyLen < 0 || off[0] + bodyLen > data.length) {
            throw new IOException("Truncated HTTPS body");
        }
        responseBody = new byte[bodyLen];
        System.arraycopy(data, off[0], responseBody, 0, bodyLen);
    }

    private static int readInt(byte[] data, int[] off) throws IOException {
        int p = off[0];
        if (p + 4 > data.length) {
            throw new IOException("Truncated HTTPS response");
        }
        off[0] = p + 4;
        return ((data[p] & 0xff) << 24)
            | ((data[p + 1] & 0xff) << 16)
            | ((data[p + 2] & 0xff) << 8)
            | (data[p + 3] & 0xff);
    }

    private static String readUtf8(byte[] data, int[] off) throws IOException {
        int len = readInt(data, off);
        if (len < 0 || off[0] + len > data.length) {
            throw new IOException("Truncated HTTPS string");
        }
        String s = new String(data, off[0], len);
        off[0] += len;
        return s;
    }

    private static KiloxHttpsConnection parseUrl(String raw, int mode) {
        int hash = indexOfChar(raw, '#');
        String reqUrl = hash >= 0 ? raw.substring(0, hash) : raw;
        String ref = hash >= 0 ? raw.substring(hash + 1) : null;
        if (reqUrl.length() < 9 || !equalsIgnoreCaseAscii(reqUrl.substring(0, 8), "https://")) {
            throw new IllegalArgumentException("Invalid HTTPS URL");
        }
        String rest = reqUrl.substring(8);
        int slash = indexOfChar(rest, '/');
        int qmark = indexOfChar(rest, '?');
        int authEnd = rest.length();
        if (slash >= 0 && slash < authEnd) {
            authEnd = slash;
        }
        if (qmark >= 0 && qmark < authEnd) {
            authEnd = qmark;
        }
        String authority = rest.substring(0, authEnd);
        if (authority.length() == 0 || indexOfChar(authority, '@') >= 0) {
            throw new IllegalArgumentException("Invalid HTTPS authority");
        }
        String host;
        int port = 443;
        if (authority.charAt(0) == '[') {
            int close = indexOfChar(authority, ']');
            if (close < 0) {
                throw new IllegalArgumentException("Invalid IPv6 host");
            }
            host = authority.substring(1, close);
            String suffix = authority.substring(close + 1);
            if (suffix.length() > 0) {
                if (suffix.charAt(0) != ':') {
                    throw new IllegalArgumentException("Invalid HTTPS port");
                }
                port = parsePort(suffix.substring(1));
            }
        } else {
            int colon = lastIndexOfChar(authority, ':');
            if (colon >= 0) {
                host = authority.substring(0, colon);
                port = parsePort(authority.substring(colon + 1));
            } else {
                host = authority;
            }
        }
        if (host.length() == 0) {
            throw new IllegalArgumentException("Empty HTTPS host");
        }
        String tail = rest.substring(authEnd);
        String file = null;
        String query = null;
        int q = indexOfChar(tail, '?');
        if (q >= 0) {
            String pathPart = tail.substring(0, q);
            file = pathPart.length() > 0 ? pathPart : null;
            query = tail.substring(q + 1);
        } else if (tail.length() > 0) {
            file = tail;
        }
        return new KiloxHttpsConnection(raw, reqUrl, host, port, file, query, ref, mode);
    }

    private static int indexOfChar(String s, char ch) {
        for (int i = 0; i < s.length(); i++) {
            if (s.charAt(i) == ch) {
                return i;
            }
        }
        return -1;
    }

    private static int lastIndexOfChar(String s, char ch) {
        for (int i = s.length() - 1; i >= 0; i--) {
            if (s.charAt(i) == ch) {
                return i;
            }
        }
        return -1;
    }

    private static String trimAscii(String s) {
        int start = 0;
        int end = s.length();
        while (start < end && s.charAt(start) <= ' ') {
            start++;
        }
        while (end > start && s.charAt(end - 1) <= ' ') {
            end--;
        }
        return s.substring(start, end);
    }

    private static int parsePort(String s) {
        try {
            int p = Integer.parseInt(s);
            if (p < 1 || p > 65535) {
                throw new IllegalArgumentException("Port out of range");
            }
            return p;
        } catch (NumberFormatException e) {
            throw new IllegalArgumentException("Invalid port");
        }
    }

    private static boolean equalsIgnoreCaseAscii(String a, String b) {
        if (a.length() != b.length()) {
            return false;
        }
        for (int i = 0; i < a.length(); i++) {
            char ca = a.charAt(i);
            char cb = b.charAt(i);
            if (ca == cb) {
                continue;
            }
            if (ca >= 'A' && ca <= 'Z') {
                ca = (char) (ca + 32);
            }
            if (cb >= 'A' && cb <= 'Z') {
                cb = (char) (cb + 32);
            }
            if (ca != cb) {
                return false;
            }
        }
        return true;
    }

    private static native void nativeCheckOpen(String url) throws IOException;
    private static native byte[] nativePerform(
        String method,
        String url,
        String reqHeaders,
        byte[] reqBody,
        int reqBodyLen
    ) throws IOException;
    private static native long nativeStart(
        String method,
        String url,
        String reqHeaders,
        byte[] reqBody,
        int reqBodyLen
    ) throws IOException;
    private static native byte[] nativePoll(long handle) throws IOException;
    private static native void nativeCancel(long handle);
}
