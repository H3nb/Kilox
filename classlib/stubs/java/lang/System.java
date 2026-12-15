// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Compile-time stub matching Kilox VM's built-in java.lang.System. */
public final class System {
    private System() {}
    public static native long currentTimeMillis();
    public static native void gc();
    public static native void arraycopy(Object src, int srcPos, Object dst, int dstPos, int length);
    public static String getProperty(String key) { return null; }
    public static void exit(int status) {}
}
