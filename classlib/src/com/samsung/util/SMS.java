// SPDX-License-Identifier: MPL-2.0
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
