// SPDX-License-Identifier: GPL-3.0-only
package printprobe;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import javax.microedition.midlet.MIDlet;

public final class PrintStreamMidlet extends MIDlet {
    static int phase;
    static int writes;
    static int flushes;
    static int closes;
    static int ready;
    static byte[] bytes;
    private PrintStream stream;

    protected void startApp() {
        bytes = new byte[6];
        PrintStream output = System.out;
        if (output != System.out || output == System.err) return;
        output.print(true);
        output.print(':');
        output.print(new char[] {'\u00e9', '\ud83d', '\ude00'});
        output.println((String) null);
        OutputStream raw = output;
        try {
            raw.write(new byte[] {'[', 'x', ']'}, 1, 1);
            raw.write(new byte[] {'.'});
        } catch (IOException unexpected) {
            return;
        }
        try {
            output.write(new byte[1], 1, 1);
            return;
        } catch (IndexOutOfBoundsException expected) {}
        System.err.println(-9223372036854775808L);
        System.err.println(-2147483648);
        System.err.println(0.1f);
        System.err.println(-0.0);
        System.gc();
        System.currentTimeMillis();

        FlaggedPrintStream flagged = new FlaggedPrintStream(new ByteArrayOutputStream());
        flagged.flag();
        if (!flagged.checkError()) return;
        stream = new PrintStream(new PrintProbeSink());
        stream.print("AB");
        if (flushes != 0 || stream.checkError()) return;
        stream.println("C!D");
        if (!stream.checkError()) return;
        stream.write(0x142);
        try {
            stream.print((char[]) null);
            return;
        } catch (NullPointerException expected) {}
        ready = 1;
    }

    protected void pauseApp() {
        phase = 2;
        stream.close();
        stream.close();
        stream.print("Z");
        if (stream.checkError() && closes == 1) ready = 2;
    }

    protected void destroyApp(boolean unconditional) {}
}

final class PrintProbeSink extends OutputStream {
    private final IOException fault = new IOException();

    public void write(int value) throws IOException {
        if (value == '!') throw fault;
        PrintStreamMidlet.bytes[PrintStreamMidlet.writes++] = (byte) value;
        if (PrintStreamMidlet.writes == 1) {
            PrintStreamMidlet.phase = 1;
            try {
                Thread.sleep(12);
            } catch (InterruptedException unexpected) {
                throw fault;
            }
        }
    }

    public void flush() throws IOException {
        PrintStreamMidlet.flushes++;
        if (PrintStreamMidlet.phase == 2) throw fault;
    }

    public void close() throws IOException {
        PrintStreamMidlet.closes++;
        throw fault;
    }
}

final class FlaggedPrintStream extends PrintStream {
    FlaggedPrintStream(OutputStream output) {
        super(output);
    }

    void flag() {
        setError();
    }
}
