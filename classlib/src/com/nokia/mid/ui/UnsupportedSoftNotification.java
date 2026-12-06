// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Package-private stub for unsupported OS SoftNotification operations.
 */
final class UnsupportedSoftNotification extends SoftNotification {
    UnsupportedSoftNotification() {
        super();
    }

    public int getId() {
        return -1;
    }

    public void post() throws SoftNotificationException {
        throw new SoftNotificationException("SoftNotification is not supported");
    }

    public void remove() throws SoftNotificationException {
        throw new SoftNotificationException("SoftNotification is not supported");
    }

    public void setListener(SoftNotificationListener listener) {
    }

    public void setText(String text, String groupText) throws SoftNotificationException {
    }

    public void setSoftkeyLabels(String softkey1Label, String softkey2Label)
        throws SoftNotificationException {
    }

    public void setImage(byte[] image) throws SoftNotificationException {
    }
}
