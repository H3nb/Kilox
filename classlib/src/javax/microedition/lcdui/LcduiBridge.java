// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Package-private native hooks bridging classlib LCDUI widgets to the VM UI state. */
final class LcduiBridge {
    private LcduiBridge() {}

    static native void notifyItemDirty(Item item);
}
