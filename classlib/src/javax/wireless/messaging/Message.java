// SPDX-License-Identifier: GPL-3.0-only
package javax.wireless.messaging;

import java.util.Date;

/** Clean-room JSR-120 WMA Message interface. */
public interface Message {
    String getAddress();
    Date getTimestamp();
    void setAddress(String addr);
}
