// SPDX-License-Identifier: GPL-3.0-only

public final class StringBufferObjectProof {
    private static StringBuffer buffer;
    private final int behavior;

    private StringBufferObjectProof(int behavior) {
        this.behavior = behavior;
    }

    public String toString() {
        if (behavior == 1) return null;
        if (behavior == 2) throw new RuntimeException();
        buffer.append('!');
        return "guest";
    }

    public static int answer() {
        buffer = new StringBuffer("start:");
        Object number = new Integer(-9);
        Object customized = new StringBufferObjectProof(0);
        if (buffer.append((Object) null) != buffer
                || buffer.append(number) != buffer
                || buffer.append(customized) != buffer
                || buffer.append(new StringBufferObjectProof(1)) != buffer) return -1;
        String expected = "start:null-9!guestnull";
        if (!buffer.toString().equals(expected)) return -2;
        try {
            buffer.append(new StringBufferObjectProof(2));
            return -3;
        } catch (RuntimeException expectedFailure) {
            // The destination must retain the text from before the failed conversion.
        }
        return buffer.toString().equals(expected) ? 42 : -5;
    }

    public static int observer() {
        return 17;
    }
}
