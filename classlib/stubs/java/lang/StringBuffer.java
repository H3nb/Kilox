// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Compile-time stub matching Kilox VM's built-in java.lang.StringBuffer. */
public final class StringBuffer {
    public StringBuffer() {}
    public StringBuffer(int length) {}
    public StringBuffer append(String str) { return this; }
    public StringBuffer append(char c) { return this; }
    public StringBuffer append(int i) { return this; }
    public StringBuffer append(long l) { return this; }
    public StringBuffer insert(int offset, int i) { return this; }
    public String toString() { return ""; }
}
