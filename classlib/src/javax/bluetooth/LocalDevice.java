// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import javax.microedition.io.Connection;

/**
 * Clean-room JSR-82 LocalDevice stub.
 */
public class LocalDevice {
    private static final LocalDevice INSTANCE = new LocalDevice();
    private final DiscoveryAgent agent = new DiscoveryAgent();
    private int discoverable = DiscoveryAgent.NOT_DISCOVERABLE;

    private LocalDevice() {
    }

    public static LocalDevice getLocalDevice() throws BluetoothStateException {
        return INSTANCE;
    }

    public static boolean isPowerOn() {
        return false;
    }

    public DiscoveryAgent getDiscoveryAgent() {
        return agent;
    }

    public String getFriendlyName() {
        return "Kilox";
    }

    public DeviceClass getDeviceClass() {
        return new DeviceClass(0);
    }

    public boolean setDiscoverable(int mode) throws BluetoothStateException {
        this.discoverable = mode;
        return false;
    }

    public int getDiscoverable() {
        return discoverable;
    }

    public static String getProperty(String property) {
        if ("bluetooth.api.version".equals(property)) {
            return "1.1";
        }
        return null;
    }

    public String getBluetoothAddress() {
        return "000000000000";
    }

    public ServiceRecord getRecord(Connection notifier) {
        if (notifier == null) {
            throw new NullPointerException();
        }
        return null;
    }

    public void updateRecord(ServiceRecord srvRecord) throws BluetoothStateException {
        if (srvRecord == null) {
            throw new NullPointerException();
        }
    }
}
