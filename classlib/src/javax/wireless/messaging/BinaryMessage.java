// SPDX-License-Identifier: GPL-3.0-only
package javax.wireless.messaging;

/** Clean-room JSR-120 WMA BinaryMessage interface. */
public interface BinaryMessage extends Message {
    byte[] getPayloadData();
    void setPayloadData(byte[] data);
}
