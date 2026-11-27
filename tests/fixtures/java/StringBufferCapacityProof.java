// SPDX-License-Identifier: GPL-3.0-only

public final class StringBufferCapacityProof {
    private static String source;
    private static String saved;
    private static String snapshot;
    private static StringBuffer copied;
    private static StringBuffer zero;
    private static StringBuffer small;
    private static StringBuffer inserted;
    private static StringBuffer edited;
    private static String beforeEdit;
    private static NullPointerException nullArgument;
    private static NullPointerException nullBuffer;
    private static NegativeArraySizeException negativeCapacity;
    private static IndexOutOfBoundsException invalidInsertion;

    public static int answer() {
        source = "\u00e9\ud83d\ude00";
        copied = new StringBuffer(source);
        zero = new StringBuffer(0);
        small = new StringBuffer(3);
        saved = copied.toString();
        try {
            new StringBuffer((String) null);
            return -1;
        } catch (NullPointerException expected) {
            nullArgument = expected;
        }
        try {
            new StringBuffer(-1);
            return -2;
        } catch (NegativeArraySizeException expected) {
            negativeCapacity = expected;
        }
        inserted = new StringBuffer(2);
        if (inserted.insert(0, "xy") != inserted || inserted.capacity() != 2) return -7;
        if (inserted.insert(1, source) != inserted || inserted.capacity() != 6) return -8;
        inserted.insert(2, "");
        inserted.insert(inserted.length(), (String) null);
        try {
            inserted.insert(-1, (String) null);
            return -9;
        } catch (IndexOutOfBoundsException expected) {
            invalidInsertion = expected;
        }
        try {
            inserted.insert(inserted.length() + 1, "");
            return -10;
        } catch (StringIndexOutOfBoundsException expected) {
            // Even an empty source requires a valid offset.
        }
        inserted.append('\u0000').append('\ud800');
        snapshot = new String(inserted);
        if (snapshot == "x\u00e9\ud83d\ude00ynull\u0000\ud800") return -12;
        inserted.append('!');
        small.setLength(9);
        small.append('a').append('\ud800');
        small.setLength(10);
        small.setLength(12);
        try {
            small.setLength(-1);
            return -14;
        } catch (IndexOutOfBoundsException expected) {
            if (small.length() != 12 || small.capacity() != 20) return -15;
        }
        if (small.insert(8, '\ud800') != small || small.insert(small.length(), 'x') != small) return -16;
        try {
            small.insert(15, 'q');
            return -17;
        } catch (IndexOutOfBoundsException expected) {
            // An invalid insertion must preserve existing code units.
        }
        try {
            new String((StringBuffer) null);
            return -13;
        } catch (NullPointerException expected) {
            nullBuffer = expected;
        }
        if (!editBuffer()) return -18;
        return continueAfterCheckpoint();
    }

    private static boolean editBuffer() {
        edited = new StringBuffer("ab\ud83d\ude00cd");
        beforeEdit = edited.toString();
        edited.setCharAt(1, '\u0000');
        if (edited.deleteCharAt(2) != edited || edited.charAt(2) != '\ude00') return false;
        if (edited.delete(3, 100) != edited || edited.delete(3, 3) != edited) return false;
        if (edited.insert(1, -9223372036854775808L) != edited) return false;
        int faults = 0;
        try { edited.delete(2, 1); }
        catch (StringIndexOutOfBoundsException expected) { faults++; }
        try { edited.setCharAt(edited.length(), 'x'); }
        catch (IndexOutOfBoundsException expected) { faults++; }
        try { edited.insert(-1, 7L); }
        catch (StringIndexOutOfBoundsException expected) { faults++; }
        return faults == 3;
    }

    private static int continueAfterCheckpoint() {
        String resized = small.toString();
        if (copied.length() != 3 || copied.capacity() != 19
                || !saved.equals(source) || saved == source
                || zero.length() != 0 || zero.capacity() != 0
                || small.length() != 14 || small.capacity() != 20
                || resized.charAt(8) != '\ud800' || resized.charAt(9) != 0
                || resized.charAt(10) != 'a' || resized.charAt(11) != 0
                || resized.charAt(12) != 0 || resized.charAt(13) != 'x') return -3;
        small = new StringBuffer(3);
        zero.append('x');
        small.ensureCapacity(-1);
        small.ensureCapacity(3);
        if (zero.length() != 1 || zero.capacity() != 2 || small.capacity() != 3) return -4;
        small.ensureCapacity(4);
        if (small.capacity() != 8 || small.length() != 0) return -5;
        small.ensureCapacity(80);
        copied.append('!');
        if (small.capacity() != 80 || small.length() != 0
                || copied.length() != 4 || copied.capacity() != 19
                || !copied.toString().equals("\u00e9\ud83d\ude00!")
                || !saved.equals("\u00e9\ud83d\ude00")) return -6;
        if (inserted.capacity() != 14 || inserted.length() != 12
                || !inserted.toString().equals("x\u00e9\ud83d\ude00ynull\u0000\ud800!")
                || !snapshot.equals("x\u00e9\ud83d\ude00ynull\u0000\ud800")) return -11;
        if (edited.length() != 23 || edited.capacity() != 46
                || !edited.toString().equals("a-9223372036854775808\u0000\ude00")
                || !beforeEdit.equals("ab\ud83d\ude00cd")) return -19;
        return 42;
    }

    public static int copyAfterPressure() {
        char[] units = new char[300000];
        units[0] = '\u00e9';
        units[units.length - 1] = '\ud800';
        StringBuffer buffer = new StringBuffer(new String(units));
        String copy = new String(buffer);
        buffer.append('!');
        return copy.length() == units.length
                && copy.charAt(0) == '\u00e9'
                && copy.charAt(units.length - 1) == '\ud800' ? 42 : -1;
    }

    public static int observer() {
        return 0;
    }
}
