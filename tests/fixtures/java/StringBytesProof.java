// SPDX-License-Identifier: GPL-3.0-only

public final class StringBytesProof {
    private static Object output;

    public static int encodeOnly() {
        output = "\u0000\u0080\u00ff\u0100\ud83d\ude00\ud800".getBytes();
        return 42;
    }

    public static int answer() {
        byte[] bytes = {0, -128, -1, 65};
        String all = new String(bytes);
        String range = new String(bytes, 1, 2);
        String empty = new String(bytes, 4, 0);
        bytes[1] = 7;
        byte[] first = all.getBytes();
        byte[] second = all.getBytes();
        first[2] = 0;
        if (all.length() != 4 || all.charAt(0) != 0 || all.charAt(1) != 128
                || all.charAt(2) != 255 || all.charAt(3) != 65
                || range.length() != 2 || range.charAt(0) != 128
                || range.charAt(1) != 255 || empty.length() != 0
                || first == second || second[2] != -1 || bytes[2] != -1) {
            return -1;
        }
        int faults = 0;
        try {
            new String((byte[]) null);
        } catch (NullPointerException expected) {
            faults++;
        }
        try {
            new String(bytes, 3, 2147483647);
        } catch (IndexOutOfBoundsException expected) {
            faults++;
        }
        try {
            new String(bytes, -1, 0);
        } catch (IndexOutOfBoundsException expected) {
            faults++;
        }
        if (faults != 3) {
            return -2;
        }
        String searched = "\u00ff\ud83d\ude00\u00ff";
        return searched.indexOf(255) == 0 && searched.indexOf(255, 1) == 3
                && searched.lastIndexOf(255) == 3 && searched.lastIndexOf(255, 1) == 0
                && searched.indexOf(255, -1) == 0 && searched.indexOf(255, 4) == -1
                && searched.lastIndexOf(255, 2147483647) == 3 && searched.lastIndexOf(255, -1) == -1
                && searched.indexOf(0xd83d) == 1 && searched.lastIndexOf(0x1f600) == -1
                ? 42 : -3;
    }
}
