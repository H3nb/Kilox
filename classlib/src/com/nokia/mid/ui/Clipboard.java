// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI 1.4 Clipboard backed by Kilox's optional HostClipboard trait.
 */
public abstract class Clipboard {
    private Clipboard() {
    }

    public static native void copyToClipboard(String text);
}
