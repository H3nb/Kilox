// SPDX-License-Identifier: GPL-3.0-only
// Original CLDC StringBuffer append, array-transfer and snapshot fixture.
public final class StringBufferProof {
    private static StringBuffer retainedBuffer;
    private static String retainedText;
    private static char[] retainedUnits;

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

    private static boolean arrayTransfers() {
        char[] source = { 'A', '\0', '\uD800', 'B', '\uDC00', 'Z' };
        char[] suffix = { 'q', 'r', 's', 't', 'u' };
        StringBuffer buffer = new StringBuffer("xy");
        if (buffer.append(source) != buffer
                || buffer.append(suffix, 1, 3) != buffer
                || buffer.append(suffix, suffix.length, 0) != buffer
                || buffer.insert(2, new char[] { '\uD83D', '\uDE00' }) != buffer
                || !same(buffer.toString(), "xy\uD83D\uDE00A\0\uD800B\uDC00Zrst")) {
            return false;
        }
        source[0] = '!';
        if (!same(buffer.toString(), "xy\uD83D\uDE00A\0\uD800B\uDC00Zrst")) {
            return false;
        }

        char[] copied = { '#', '#', '#', '#', '#', '#', '#', '#', '#', '#', '#', '#' };
        buffer.getChars(2, 8, copied, 3);
        if (copied[0] != '#' || copied[1] != '#' || copied[2] != '#'
                || copied[3] != '\uD83D' || copied[4] != '\uDE00'
                || copied[5] != 'A' || copied[6] != '\0' || copied[7] != '\uD800'
                || copied[8] != 'B' || copied[9] != '#' || copied[10] != '#'
                || copied[11] != '#') {
            return false;
        }
        char[] edge = { '#', '#', '#' };
        buffer.getChars(10, 13, edge, 0);
        if (edge[0] != 'r' || edge[1] != 's' || edge[2] != 't') {
            return false;
        }

        String beforeFailure = buffer.toString();
        try {
            buffer.append(suffix, -1, 1);
            return false;
        } catch (StringIndexOutOfBoundsException wrong) {
            return false;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            buffer.append(suffix, 4, 2);
            return false;
        } catch (StringIndexOutOfBoundsException wrong) {
            return false;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            buffer.insert(-1, suffix);
            return false;
        } catch (StringIndexOutOfBoundsException expected) {
        }
        try {
            buffer.getChars(1, 4, copied, 10);
            return false;
        } catch (StringIndexOutOfBoundsException wrong) {
            return false;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            buffer.getChars(-1, 1, copied, 0);
            return false;
        } catch (StringIndexOutOfBoundsException wrong) {
            return false;
        } catch (IndexOutOfBoundsException expected) {
        }
        if (!same(buffer.toString(), beforeFailure)
                || copied[0] != '#' || copied[1] != '#' || copied[2] != '#'
                || copied[3] != '\uD83D' || copied[4] != '\uDE00'
                || copied[5] != 'A' || copied[6] != '\0' || copied[7] != '\uD800'
                || copied[8] != 'B' || copied[9] != '#' || copied[10] != '#'
                || copied[11] != '#') {
            return false;
        }

        try {
            buffer.append((char[]) null);
            return false;
        } catch (NullPointerException expected) {
        }
        try {
            buffer.insert(0, (char[]) null);
            return false;
        } catch (NullPointerException expected) {
        }
        try {
            buffer.getChars(0, 0, null, 0);
            return false;
        } catch (NullPointerException expected) {
        }
        if (!same(buffer.toString(), beforeFailure)) {
            return false;
        }
        retainedUnits = copied;
        return true;
    }

    public static int answer() {
        if (!arrayTransfers()) {
            return 0;
        }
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
        if (retainedBuffer == null || retainedText == null || retainedUnits == null) {
            return 0;
        }
        String current = retainedBuffer.toString();
        if (current != retainedText && same(retainedText, "seed")
                && same(current,
                        "seednull\uD83D\uDE000123456789ABCDEFGHIJ")
                && retainedUnits[0] == '#' && retainedUnits[3] == '\uD83D'
                && retainedUnits[4] == '\uDE00' && retainedUnits[6] == '\0'
                && retainedUnits[7] == '\uD800' && retainedUnits[8] == 'B'
                && retainedUnits[11] == '#') {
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
