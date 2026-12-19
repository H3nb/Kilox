// SPDX-License-Identifier: MPL-2.0
package javax.bluetooth;

/**
 * Clean-room JSR-82 DeviceClass.
 */
public class DeviceClass {
    private final int record;

    public DeviceClass(int record) {
        if ((record & 0xFF000000) != 0) {
            throw new IllegalArgumentException();
        }
        this.record = record;
    }

    public int getServiceClasses() {
        return record & 0x00FFE000;
    }

    public int getMajorDeviceClass() {
        return record & 0x00001F00;
    }

    public int getMinorDeviceClass() {
        return record & 0x000000FC;
    }
}
