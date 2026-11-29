// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

/**
 * Clean-room JSR-82 DiscoveryAgent stub (no local Bluetooth radio).
 */
public class DiscoveryAgent {
    public static final int NOT_DISCOVERABLE = 0x00;
    public static final int GIAC = 0x9E8B33;
    public static final int LIAC = 0x9E8B00;
    public static final int CACHED = 0x00;
    public static final int PREKNOWN = 0x01;

    DiscoveryAgent() {
    }

    public RemoteDevice[] retrieveDevices(int option) {
        if (option != CACHED && option != PREKNOWN) {
            throw new IllegalArgumentException();
        }
        return null;
    }

    public boolean startInquiry(int accessCode, DiscoveryListener listener)
            throws BluetoothStateException {
        if (listener == null) {
            throw new NullPointerException();
        }
        throw new BluetoothStateException("Bluetooth unavailable");
    }

    public boolean cancelInquiry(DiscoveryListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        return false;
    }

    public int searchServices(int[] attrSet, UUID[] uuidSet, RemoteDevice btDev,
            DiscoveryListener discListener) throws BluetoothStateException {
        if (uuidSet == null || btDev == null || discListener == null) {
            throw new NullPointerException();
        }
        throw new BluetoothStateException("Bluetooth unavailable");
    }

    public boolean cancelServiceSearch(int transID) {
        return false;
    }

    public String selectService(UUID uuid, int security, boolean master)
            throws BluetoothStateException {
        if (uuid == null) {
            throw new NullPointerException();
        }
        return null;
    }
}
