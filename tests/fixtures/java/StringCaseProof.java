// SPDX-License-Identifier: GPL-3.0-only
public final class StringCaseProof {
    private static String upper;
    private static String lower;
    private static String convertedLower;
    private static String convertedUpper;
    private static String nonLatin;
    private static String nonLatinLower;
    private static String nonLatinUpper;
    private static NullPointerException fault;

    public static int answer() {
        upper = new String(new char[] {'A', 0x00c0, 0x00d6, 0x00d8, 0x00de, 0, 0xd800});
        lower = new String(new char[] {'a', 0x00e0, 0x00f6, 0x00f8, 0x00fe, 0, 0xd800});
        convertedLower = new String(new char[] {
                'A', 'Z', 0x00c0, 0x00d6, 0x00d7, 0x00d8, 0x00de,
                0x00df, 0x00ff, 0x0130, 0x03a9, 0xd800, 0xdc00
        }).toLowerCase();
        convertedUpper = new String(new char[] {
                'a', 'z', 0x00e0, 0x00f6, 0x00f7, 0x00f8, 0x00fe,
                0x00df, 0x00ff, 0x0130, 0x03c9, 0xd800, 0xdc00
        }).toUpperCase();
        nonLatin = new String(new char[] {
                0x0130, 0x03a9, 0x03c9, 0xd800, 0xdc00, 0xd83d, 0xde00
        });
        nonLatinLower = nonLatin.toLowerCase();
        nonLatinUpper = nonLatin.toUpperCase();
        String missing = null;
        if (upper.equalsIgnoreCase(missing)) return -1;
        try {
            missing.equalsIgnoreCase(lower);
            return -2;
        } catch (NullPointerException expected) {
            fault = expected;
        }
        return verify();
    }

    private static int verify() {
        if (!convertedLower.equals(new String(new char[] {
                'a', 'z', 0x00e0, 0x00f6, 0x00d7, 0x00f8, 0x00fe,
                0x00df, 0x00ff, 0x0130, 0x03a9, 0xd800, 0xdc00
        }))) return -10;
        if (!convertedUpper.equals(new String(new char[] {
                'A', 'Z', 0x00c0, 0x00d6, 0x00f7, 0x00d8, 0x00de,
                0x00df, 0x00ff, 0x0130, 0x03c9, 0xd800, 0xdc00
        }))) return -11;
        if (!nonLatin.equals(nonLatinLower) || !nonLatin.equals(nonLatinUpper)) return -12;
        if (!upper.equalsIgnoreCase(lower) || !lower.equalsIgnoreCase(upper)) return -3;
        if (upper.equals(lower) || upper.charAt(5) != 0 || upper.charAt(6) != 0xd800) return -4;
        if (!"".equalsIgnoreCase("") || !"AZ".equalsIgnoreCase("az")) return -5;
        if ("AZ".equalsIgnoreCase("az!") || "A".equalsIgnoreCase("B")) return -6;
        if ("\u00d7".equalsIgnoreCase("\u00f7") || "\u00df".equalsIgnoreCase("SS")) return -7;
        if ("\u03a9".equalsIgnoreCase("\u03c9")) return -8;
        if (upper.equalsIgnoreCase(new String(new char[] {
                'a', 0x00e0, 0x00f6, 0x00f8, 0x00fe, 0, 0xd801
        }))) return -9;
        return 42;
    }
}
