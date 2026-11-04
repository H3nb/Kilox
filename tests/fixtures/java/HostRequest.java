/* SPDX-License-Identifier: GPL-3.0-only */
public final class HostRequest {
    static native int hostEcho(int value);
    static native int unsupportedResource(int value);

    public static int evaluate() {
        return 5 + hostEcho(7);
    }

    public static int longPrefix() {
        return (int) (5L + hostEcho(7));
    }

    public static int twice() {
        return hostEcho(7) + hostEcho(7);
    }

    public static int evaluateUnsupported() {
        return unsupportedResource(9);
    }
}
