// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI 1.4 Clipboard backed by Kilox's optional HostClipboard trait.
 */
public abstract class Clipboard {
    private Clipboard() {
    }

    public static native void copyToClipboard(String text);
}
