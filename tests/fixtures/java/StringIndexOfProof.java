// SPDX-License-Identifier: GPL-3.0-only
public final class StringIndexOfProof {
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

    public static int answer() {
        return substringMatches() == 42
                && fromIndexRules() == 42
                && nullArguments() == 42
                && utf16Units() == 42 ? 42 : 0;
    }
}
