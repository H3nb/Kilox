// SPDX-License-Identifier: MPL-2.0
package javax.wireless.messaging;

/** Clean-room JSR-120 WMA TextMessage interface. */
public interface TextMessage extends Message {
    String getPayloadText();
    void setPayloadText(String data);
}
