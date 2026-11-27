// SPDX-License-Identifier: GPL-3.0-only
public final class StringIndexOfProof {
    private static int stringCalls;
    private String description;

    public String toString() {
        ++stringCalls;
        if (stringCalls == 3) {
            throw new RuntimeException();
        }
        return description;
    }

    public static int objectValue() {
        StringIndexOfProof guest = new StringIndexOfProof();
        guest.description = "guest description";
        if (!String.valueOf((Object) null).equals("null")
                || String.valueOf((Object) guest.description) != guest.description
                || String.valueOf(guest) != guest.description || stringCalls != 1) {
            return 0;
        }
        guest.description = null;
        if (String.valueOf(guest) != null || stringCalls != 2) {
            return 0;
        }
        try {
            String.valueOf(guest);
            return 0;
        } catch (RuntimeException expected) {
            return stringCalls == 3 ? 42 : 0;
        }
    }

    public static int substringMatches() {
        String value = new String(new char[] {'A', 'B', 'A', 'B', 'A'});
        String aba = new String(new char[] {'A', 'B', 'A'});
        String ba = new String(new char[] {'B', 'A'});
        String absent = new String(new char[] {'X', 'A'});
        return value.indexOf(aba) == 0
                && value.indexOf(ba) == 1
                && value.indexOf(aba, 1) == 2
                && value.indexOf(ba, 2) == 3
                && value.indexOf(absent) == -1
                && value.indexOf(new String()) == 0 ? 42 : 0;
    }

    public static int fromIndexRules() {
        String value = new String(new char[] {'A', 'B', 'A', 'B', 'A'});
        String aba = new String(new char[] {'A', 'B', 'A'});
        String empty = new String();
        int length = value.length();
        return value.indexOf(aba, -2147483648) == 0
                && value.indexOf(aba, 1) == 2
                && value.indexOf(aba, 3) == -1
                && value.indexOf(aba, length) == -1
                && value.indexOf(empty, length) == length
                && value.indexOf(empty, length + 1) == -1
                && value.indexOf(empty, 2147483647) == -1
                && value.indexOf(empty, -2147483648) == 0 ? 42 : 0;
    }

    public static int nullArguments() {
        String value = new String(new char[] {'A', 'B', 'A'});
        try {
            value.indexOf((String) null);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            value.indexOf((String) null, 2147483647);
            return 0;
        } catch (NullPointerException expected) {
        }
        return 42;
    }

    public static int utf16Units() {
        String value = new String(new char[] {
            (char) 0xd83d, (char) 0xde00, 'X', (char) 0xd83d, (char) 0xde00
        });
        String pair = new String(new char[] {(char) 0xd83d, (char) 0xde00});
        String lowThenX = new String(new char[] {(char) 0xde00, 'X'});
        return value.indexOf(pair) == 0
                && value.indexOf(pair, 1) == 3
                && value.indexOf(lowThenX) == 1 ? 42 : 0;
    }

    public static int replacement() {
        String original = new String(new char[] {'A', (char) 0xd800, 'A', 'B'});
        String replaced = original.replace('A', (char) 0xdfff);
        String equalCopy = original.replace('B', 'B');
        return replaced != original
                && replaced.equals(new String(new char[] {(char) 0xdfff, (char) 0xd800,
                        (char) 0xdfff, 'B'}))
                && original.charAt(0) == 'A'
                && equalCopy != original && equalCopy.equals(original)
                && original.replace('X', 'Y') == original ? 42 : 0;
    }

    public static int regions() {
        String original = new String(new char[] {'A', (char) 0x00c9, (char) 0xd800});
        String other = new String(new char[] {'X', (char) 0x00e9, (char) 0xd800});
        if (!original.regionMatches(true, 1, other, 1, 2)
                || original.regionMatches(false, 1, other, 1, 2)
                || original.regionMatches(true, 0, other, 0, 3)
                || original.regionMatches(true, -1, other, 1, 1)
                || original.regionMatches(true, 1, other, -1, 1)
                || original.regionMatches(true, 1, other, 1, 2147483647)
                || !original.regionMatches(false, 3, other, 3, 0)
                || !original.regionMatches(false, 4, other, 4, -1)) {
            return 0;
        }
        try {
            original.regionMatches(true, 0, null, 0, 0);
            return 0;
        } catch (NullPointerException expected) {
            return 42;
        }
    }

    public static int staticConversions() {
        char[] units = new char[] {'Q', (char) 0xd800, 'Z'};
        String all = String.valueOf(units);
        String slice = String.valueOf(units, 1, 1);
        String empty = String.valueOf(units, 3, 0);
        units[1] = 'x';
        if (all.length() != 3 || all.charAt(1) != (char) 0xd800
                || slice.length() != 1 || slice.charAt(0) != (char) 0xd800
                || empty.length() != 0
                || !String.valueOf((char) 0xd800).equals(slice)
                || !String.valueOf(true).equals("true")
                || !String.valueOf(false).equals("false")
                || !String.valueOf(-2147483648).equals("-2147483648")
                || !String.valueOf(-9223372036854775808L).equals("-9223372036854775808")
                || !String.valueOf(-0.0d).equals("-0.0")) {
            return 0;
        }
        try {
            String.valueOf((char[]) null);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            String.valueOf(units, 2, 2147483647);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
            return 42;
        }
    }

    public static int answer() {
        return substringMatches() == 42
                && fromIndexRules() == 42
                && nullArguments() == 42
                && utf16Units() == 42 ? 42 : 0;
    }
}
