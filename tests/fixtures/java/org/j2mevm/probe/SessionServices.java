// SPDX-License-Identifier: GPL-3.0-only
package org.j2mevm.probe;

public final class SessionServices {
    public static native int setPixel(int x, int y, int color);
    public static native int putRecordInt(int id, int value);
    public static native int getRecordInt(int id);
}
