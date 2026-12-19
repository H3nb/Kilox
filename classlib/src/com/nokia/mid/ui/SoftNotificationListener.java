// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI SoftNotificationListener (OS-specific stub boundary).
 */
public interface SoftNotificationListener {
    void notificationSelected(SoftNotification notification);

    void notificationDismissed(SoftNotification notification);
}
