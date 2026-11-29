// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import java.io.IOException;
import javax.microedition.io.Connection;

/**
 * Clean-room JSR-82 RemoteDevice.
 */
public class RemoteDevice {
    private final String address;

    protected RemoteDevice(String address) {
        if (address == null) {
            throw new NullPointerException();
        }
        this.address = address.toUpperCase();
    }

    public boolean isTrustedDevice() {
        return false;
    }

    public String getFriendlyName(boolean alwaysAsk) throws IOException {
        return address;
    }

    public final String getBluetoothAddress() {
        return address;
    }

    public boolean equals(Object obj) {
        if (obj == this) {
            return true;
        }
        if (!(obj instanceof RemoteDevice)) {
            return false;
        }
        return address.equals(((RemoteDevice) obj).address);
    }

    public int hashCode() {
        return address.hashCode();
    }

    public static RemoteDevice getRemoteDevice(Connection conn) throws IOException {
        if (conn == null) {
            throw new NullPointerException();
        }
        throw new IllegalArgumentException();
    }

    public boolean authenticate() throws IOException {
        return false;
    }

    public boolean authorize(Connection conn) throws IOException {
        return false;
    }

    public boolean encrypt(Connection conn, boolean on) throws IOException {
        return false;
    }

    public boolean isAuthenticated() {
        return false;
    }

    public boolean isAuthorized(Connection conn) throws IOException {
        return false;
    }

    public boolean isEncrypted() {
        return false;
    }
}
