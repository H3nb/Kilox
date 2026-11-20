// SPDX-License-Identifier: GPL-3.0-only
// Original CLDC StringBuffer append and snapshot fixture.
public final class StringBufferProof {
    private static StringBuffer retainedBuffer;
    private static String retainedText;

    public static volatile StringBuffer sharedBuffer;
    public static volatile int holderEntered;
    public static volatile int holderCompleted;
    public static volatile int appendStarted;
    public static volatile int appendCompleted;
    public static volatile int holderInterrupted;
    public static Thread holderThread;
    public static Thread appenderThread;

    public StringBufferProof() {
    }

    private static boolean same(String actual, String expected) {
        return expected.equals(actual);
    }

    public static int answer() {
        StringBuffer buffer = new StringBuffer();
        if (buffer.append("seed") != buffer) {
            return 0;
        }

        String oldText = buffer.toString();
        retainedBuffer = buffer;
        retainedText = oldText;
        if (!same(oldText, "seed")) {
            return 0;
        }

        if (buffer.append((String) null) != buffer
                || !same(buffer.toString(), "seednull")) {
            return 0;
        }

        String pair = "\uD83D\uDE00";
        if (buffer.append(pair) != buffer
                || !same(buffer.toString(), "seednull\uD83D\uDE00")) {
            return 0;
        }

        String growth = "0123456789ABCDEFGHIJ";
        if (buffer.append(growth) != buffer) {
            return 0;
        }
        String current = buffer.toString();
        if (current == oldText
                || !same(oldText, "seed")
                || !same(current,
                        "seednull\uD83D\uDE000123456789ABCDEFGHIJ")
                || observer() != 17) {
            return 0;
        }
        StringBuffer primitives = new StringBuffer();
        if (primitives.append('\uD800').append('\0').append(true).append(false)
                .append(-2147483648).append(0).append(9223372036854775807L) != primitives
                || !same(primitives.toString(),
                        "\uD800\0truefalse-214748364809223372036854775807")) {
            return 0;
        }
        return 42;
    }

    public static int observer() {
        if (retainedBuffer == null || retainedText == null) {
            return 0;
        }
        String current = retainedBuffer.toString();
        if (current != retainedText && same(retainedText, "seed")
                && same(current,
                        "seednull\uD83D\uDE000123456789ABCDEFGHIJ")) {
            return 17;
        }
        return 0;
    }

    public static int startContention() {
        sharedBuffer = null;
        holderEntered = 0;
        holderCompleted = 0;
        appendStarted = 0;
        appendCompleted = 0;
        holderInterrupted = 0;
        holderThread = new StringBufferContentionHolder();
        appenderThread = new StringBufferContentionAppender();
        holderThread.start();
        appenderThread.start();
        return 42;
    }

    public static int contentionObserver() {
        if (sharedBuffer != null && holderCompleted == 1
                && appendStarted == 1 && appendCompleted == 1
                && holderInterrupted == 0
                && same(sharedBuffer.toString(), "hold-9223372036854775808")) {
            return 17;
        }
        return 0;
    }
}
