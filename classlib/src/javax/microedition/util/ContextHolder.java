// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.util;

import java.io.InputStream;

/**
 * Clean-room compatibility helper for MIDlets calling
 * ContextHolder.getResourceAsStream(Class, String).
 */
public final class ContextHolder {
    private ContextHolder() {
    }

    public static InputStream getResourceAsStream(Class resClass, String resName) {
        if (resName == null) {
            throw new NullPointerException();
        }
        if (resClass != null) {
            return resClass.getResourceAsStream(resName);
        }
        return new Object().getClass().getResourceAsStream(resName);
    }
}
