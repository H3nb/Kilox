// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI SoftNotificationListener (OS-specific stub boundary).
 */
public interface SoftNotificationListener {
    void notificationSelected(SoftNotification notification);

    void notificationDismissed(SoftNotification notification);
}
