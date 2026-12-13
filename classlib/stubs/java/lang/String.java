// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Compile-time stub matching Kilox VM's built-in java.lang.String. */
public final class String {
    public String() {}
    public String(StringBuffer buffer) {}
    public String(byte[] value, int offset, int count) {}
    public String(char[] value, int offset, int count) {}
    public int length() { return 0; }
    public char charAt(int index) { return 0; }
    public void getChars(int srcBegin, int srcEnd, char[] dst, int dstBegin) {}
    public String substring(int beginIndex) { return ""; }
    public String substring(int beginIndex, int endIndex) { return ""; }
    public boolean startsWith(String prefix) { return false; }
    public boolean endsWith(String suffix) { return false; }
    public String toUpperCase() { return ""; }
    public byte[] getBytes() { return null; }
    public static String valueOf(boolean value) { return ""; }
    public static String valueOf(char value) { return ""; }
    public static String valueOf(char[] value) { return ""; }
    public static String valueOf(int value) { return ""; }
    public static String valueOf(long value) { return ""; }
}
