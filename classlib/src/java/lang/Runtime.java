// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/**
 * Clean-room CLDC 1.1 Runtime implementation backed by NativeRegistry hooks.
 */
public class Runtime {
    private static Runtime current;

    private Runtime() {}

    public static Runtime getRuntime() {
        if (current == null) {
            current = new Runtime();
        }
        return current;
    }

    public void exit(int status) {
        throw new SecurityException();
    }

    public native long freeMemory();

    public native long totalMemory();

    public void gc() {
        System.gc();
    }
}
