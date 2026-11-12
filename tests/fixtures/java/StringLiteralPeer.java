// SPDX-License-Identifier: GPL-3.0-only
public final class StringLiteralPeer {
    private StringLiteralPeer() {
        super();
    }

    public static String sameValue() {
        return "WIDE_MARKER";
    }

    public static String launchValue() {
        return "BOOT";
    }

    public static String utf16Literal() {
        return "A\u0000\uD800B\uDC00Z";
    }
}
