// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.midlet;

/**
 * Clean-room Nokia S40 MIDlet invocation argument update listener.
 *
 * Narrow compatibility surface observed in Nokia S40 MIDlets implementing
 * {@code onArgsUpdated()} alongside {@link InvocationManager#setInvocationListener}.
 */
public interface InvocationListener {
    void onArgsUpdated();
}
