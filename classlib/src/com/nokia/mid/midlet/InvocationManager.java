// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.midlet;

/**
 * Clean-room Nokia S40 MIDlet invocation listener registry.
 *
 * Keeps the registered listener in deterministic guest-heap state so VM
 * snapshots preserve registration cleanly.
 */
public final class InvocationManager {
    private static InvocationListener listener;

    private InvocationManager() {}

    public static void setInvocationListener(InvocationListener listener) {
        InvocationManager.listener = listener;
    }

    public static InvocationListener getInvocationListener() {
        return listener;
    }
}
