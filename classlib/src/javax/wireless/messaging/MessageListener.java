// SPDX-License-Identifier: GPL-3.0-only
package javax.wireless.messaging;

/** Clean-room JSR-120 WMA MessageListener interface. */
public interface MessageListener {
    void notifyIncomingMessage(MessageConnection conn);
}
