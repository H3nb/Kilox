// SPDX-License-Identifier: MPL-2.0
package javax.wireless.messaging;

/** Clean-room JSR-120 WMA BinaryMessage interface. */
public interface BinaryMessage extends Message {
    byte[] getPayloadData();
    void setPayloadData(byte[] data);
}
