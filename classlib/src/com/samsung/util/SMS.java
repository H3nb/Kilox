// SPDX-License-Identifier: GPL-3.0-only
package com.samsung.util;

public class SMS {
    public static boolean isSupported() {
        return false;
    }

    public static void send(SM sm) {
        if (sm == null) {
            throw new NullPointerException();
        }
        throw new SecurityException("Samsung SMS not supported");
    }
}
