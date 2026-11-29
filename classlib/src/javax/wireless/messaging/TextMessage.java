// SPDX-License-Identifier: GPL-3.0-only
package javax.wireless.messaging;

/** Clean-room JSR-120 WMA TextMessage interface. */
public interface TextMessage extends Message {
    String getPayloadText();
    void setPayloadText(String data);
}
