// SPDX-License-Identifier: GPL-3.0-only
package java.io;

/** Clean-room CLDC 1.1 OutputStreamWriter implementation. */
public class OutputStreamWriter extends Writer {
    private static final int ENC_ISO8859_1 = 0;
    private static final int ENC_UTF8 = 1;
    private static final int ENC_ASCII = 2;
    private static final int ENC_UTF16BE = 3;
    private static final int ENC_UTF16LE = 4;

    private static native int legacyEncoding(String name);
    private static native int encodeLegacyChar(int encoding, char ch);

    private final OutputStream out;
    private final int encoding;
    private boolean closed;
    private int pendingHighSurrogate;

    public OutputStreamWriter(OutputStream os) {
        super(os);
        if (os == null) {
            throw new NullPointerException();
        }
        this.out = os;
        this.encoding = ENC_ISO8859_1;
    }

    public OutputStreamWriter(OutputStream os, String enc) throws UnsupportedEncodingException {
        super(os);
        if (os == null || enc == null) {
            throw new NullPointerException();
        }
        this.out = os;
        this.encoding = resolveEncoding(enc);
    }

    private static int resolveEncoding(String enc) throws UnsupportedEncodingException {
        if (equalsIgnoreCase(enc, "ISO-8859-1")
                || equalsIgnoreCase(enc, "ISO8859-1")
                || equalsIgnoreCase(enc, "ISO8859_1")
                || equalsIgnoreCase(enc, "ISO_8859_1")
                || equalsIgnoreCase(enc, "8859_1")
                || equalsIgnoreCase(enc, "LATIN1")) {
            return ENC_ISO8859_1;
        }
        if (equalsIgnoreCase(enc, "UTF-8") || equalsIgnoreCase(enc, "UTF8")) {
            return ENC_UTF8;
        }
        if (equalsIgnoreCase(enc, "US-ASCII") || equalsIgnoreCase(enc, "ASCII")) {
            return ENC_ASCII;
        }
        if (equalsIgnoreCase(enc, "UTF-16BE")
                || equalsIgnoreCase(enc, "UTF-16")
                || equalsIgnoreCase(enc, "UNICODEBIGUNMARKED")) {
            return ENC_UTF16BE;
        }
        if (equalsIgnoreCase(enc, "UTF-16LE") || equalsIgnoreCase(enc, "UNICODELITTLEUNMARKED")) {
            return ENC_UTF16LE;
        }
        int legacy = legacyEncoding(enc);
        if (legacy >= 0) {
            return legacy;
        }
        throw new UnsupportedEncodingException(enc);
    }

    private static boolean equalsIgnoreCase(String a, String b) {
        int len = a.length();
        if (len != b.length()) {
            return false;
        }
        for (int i = 0; i < len; i++) {
            char ca = a.charAt(i);
            char cb = b.charAt(i);
            if (ca >= 'a' && ca <= 'z') {
                ca = (char) (ca - 32);
            }
            if (cb >= 'a' && cb <= 'z') {
                cb = (char) (cb - 32);
            }
            if (ca != cb) {
                return false;
            }
        }
        return true;
    }

    private void ensureOpen() throws IOException {
        if (this.closed) {
            throw new IOException("Stream closed");
        }
    }

    private void writeChar(char ch) throws IOException {
        if (this.encoding == ENC_ISO8859_1) {
            this.out.write(ch <= 0xFF ? ch : '?');
            return;
        }
        if (this.encoding == ENC_ASCII) {
            this.out.write(ch <= 0x7F ? ch : '?');
            return;
        }
        if (this.encoding == ENC_UTF16BE) {
            this.out.write((ch >>> 8) & 0xFF);
            this.out.write(ch & 0xFF);
            return;
        }
        if (this.encoding == ENC_UTF16LE) {
            this.out.write(ch & 0xFF);
            this.out.write((ch >>> 8) & 0xFF);
            return;
        }
        // Both UTF-8 and the legacy encoders treat a surrogate pair as one character.
        if (this.pendingHighSurrogate != 0) {
            int high = this.pendingHighSurrogate;
            this.pendingHighSurrogate = 0;
            if (ch >= 0xDC00 && ch <= 0xDFFF) {
                if (this.encoding != ENC_UTF8) {
                    this.out.write('?');
                    return;
                }
                int cp = 0x10000 + (((high - 0xD800) << 10) | (ch - 0xDC00));
                this.out.write(0xF0 | ((cp >>> 18) & 0x07));
                this.out.write(0x80 | ((cp >>> 12) & 0x3F));
                this.out.write(0x80 | ((cp >>> 6) & 0x3F));
                this.out.write(0x80 | (cp & 0x3F));
                return;
            }
            this.out.write('?');
        }
        if (ch >= 0xD800 && ch <= 0xDBFF) {
            this.pendingHighSurrogate = ch;
            return;
        }
        if (ch >= 0xDC00 && ch <= 0xDFFF) {
            this.out.write('?');
            return;
        }
        if (this.encoding != ENC_UTF8) {
            int encoded = encodeLegacyChar(this.encoding, ch);
            if (encoded > 0xFF) {
                this.out.write(encoded >>> 8);
            }
            this.out.write(encoded & 0xFF);
        } else if (ch < 0x80) {
            this.out.write(ch);
        } else if (ch < 0x800) {
            this.out.write(0xC0 | ((ch >>> 6) & 0x1F));
            this.out.write(0x80 | (ch & 0x3F));
        } else {
            this.out.write(0xE0 | ((ch >>> 12) & 0x0F));
            this.out.write(0x80 | ((ch >>> 6) & 0x3F));
            this.out.write(0x80 | (ch & 0x3F));
        }
    }

    public void write(int c) throws IOException {
        synchronized (this.lock) {
            ensureOpen();
            writeChar((char) c);
        }
    }

    public void write(char[] cbuf, int off, int len) throws IOException {
        synchronized (this.lock) {
            ensureOpen();
            if (cbuf == null) {
                throw new NullPointerException();
            }
            if (off < 0 || len < 0 || off > cbuf.length - len) {
                throw new IndexOutOfBoundsException();
            }
            for (int i = 0; i < len; i++) {
                writeChar(cbuf[off + i]);
            }
        }
    }

    public void write(String str, int off, int len) throws IOException {
        synchronized (this.lock) {
            ensureOpen();
            if (str == null) {
                throw new NullPointerException();
            }
            if (off < 0 || len < 0 || off > str.length() - len) {
                throw new IndexOutOfBoundsException();
            }
            for (int i = 0; i < len; i++) {
                writeChar(str.charAt(off + i));
            }
        }
    }

    public void flush() throws IOException {
        synchronized (this.lock) {
            ensureOpen();
            this.out.flush();
        }
    }

    public void close() throws IOException {
        synchronized (this.lock) {
            if (this.closed) {
                return;
            }
            this.closed = true;
            if (this.pendingHighSurrogate != 0) {
                this.pendingHighSurrogate = 0;
                this.out.write('?');
            }
            this.out.flush();
            this.out.close();
        }
    }
}
