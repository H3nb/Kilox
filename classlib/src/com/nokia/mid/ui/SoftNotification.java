// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI SoftNotification OS-specific boundary stub.
 *
 * System property `com.nokia.mid.ui.softnotification` honestly reports `"false"`.
 */
public abstract class SoftNotification {
    protected SoftNotification() {
    }

    public static SoftNotification newInstance() {
        return new UnsupportedSoftNotification();
    }

    public static SoftNotification newInstance(int notificationId) {
        return new UnsupportedSoftNotification();
    }

    public abstract int getId();

    public abstract void post() throws SoftNotificationException;

    public abstract void remove() throws SoftNotificationException;

    public abstract void setListener(SoftNotificationListener listener);

    public abstract void setText(String text, String groupText) throws SoftNotificationException;

    public abstract void setSoftkeyLabels(String softkey1Label, String softkey2Label)
        throws SoftNotificationException;

    public abstract void setImage(byte[] image) throws SoftNotificationException;
}
