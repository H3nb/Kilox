// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import java.io.IOException;

/**
 * Clean-room JSR-82 BluetoothConnectionException.
 */
public class BluetoothConnectionException extends IOException {
    public static final int UNKNOWN_PSM = 0x0001;
    public static final int SECURITY_BLOCK = 0x0002;
    public static final int NO_RESOURCES = 0x0003;
    public static final int FAILED_NOINFO = 0x0004;
    public static final int TIMEOUT = 0x0005;
    public static final int UNACCEPTABLE_PARAMS = 0x0006;

    private final int errorCode;

    public BluetoothConnectionException(int error) {
        super();
        this.errorCode = error;
    }

    public BluetoothConnectionException(int error, String msg) {
        super(msg);
        this.errorCode = error;
    }

    public int getStatus() {
        return errorCode;
    }
}
