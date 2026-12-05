// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class PrintStream extends OutputStream {
    private final OutputStream destination;
    private final boolean autoFlush;
    private boolean error;
    private boolean closed;

    public PrintStream(OutputStream out) { this(out, false); }

    public PrintStream(OutputStream out, boolean autoFlush) {
        if (out == null) throw new NullPointerException();
        destination = out;
        this.autoFlush = autoFlush;
    }

    public synchronized boolean checkError() {
        if (!closed) flush();
        return error;
    }

    protected synchronized void setError() { error = true; }

    public synchronized void flush() {
        if (closed) {
            error = true;
            return;
        }
        flushDestination();
    }

    private void flushDestination() {
        try {
            destination.flush();
        } catch (IOException fault) {
            error = true;
        }
    }

    public synchronized void close() {
        if (closed) return;
        closed = true;
        flushDestination();
        try {
            destination.close();
        } catch (IOException fault) {
            error = true;
        }
    }

    public synchronized void write(int value) {
        if (closed) {
            error = true;
            return;
        }
        try {
            destination.write(value);
            if (autoFlush && (value & 255) == '\n') destination.flush();
        } catch (IOException fault) {
            error = true;
        }
    }

    public synchronized void write(byte[] bytes, int offset, int length) {
        if (closed) {
            error = true;
            return;
        }
        try {
            destination.write(bytes, offset, length);
            if (autoFlush) destination.flush();
        } catch (IOException fault) {
            error = true;
        }
    }

    private void printText(String text) {
        if (closed) {
            error = true;
            return;
        }
        byte[] bytes = text.getBytes();
        try {
            destination.write(bytes, 0, bytes.length);
            if (autoFlush) {
                for (int i = 0; i < bytes.length; i++) {
                    if (bytes[i] == '\n') {
                        destination.flush();
                        break;
                    }
                }
            }
        } catch (IOException fault) {
            error = true;
        }
    }

    public synchronized void print(boolean value) { printText(String.valueOf(value)); }
    public synchronized void print(char value) { printText(String.valueOf(value)); }
    public synchronized void print(char[] value) {
        if (closed) {
            error = true;
            return;
        }
        printText(String.valueOf(value));
    }
    public synchronized void print(int value) { printText(String.valueOf(value)); }
    public synchronized void print(long value) { printText(String.valueOf(value)); }
    public synchronized void print(float value) { printText(Float.toString(value)); }
    public synchronized void print(double value) { printText(Double.toString(value)); }
    public synchronized void print(String value) { printText(value == null ? "null" : value); }
    public synchronized void print(Object value) { print(value == null ? null : value.toString()); }

    public void println() { write('\n'); }
    public synchronized void println(boolean value) { print(value); println(); }
    public synchronized void println(char value) { print(value); println(); }
    public synchronized void println(char[] value) { print(value); println(); }
    public synchronized void println(int value) { print(value); println(); }
    public synchronized void println(long value) { print(value); println(); }
    public synchronized void println(float value) { print(value); println(); }
    public synchronized void println(double value) { print(value); println(); }
    public synchronized void println(String value) { print(value); println(); }
    public synchronized void println(Object value) { print(value); println(); }
}
