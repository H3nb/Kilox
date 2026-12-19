// SPDX-License-Identifier: MPL-2.0
package javax.bluetooth;

import java.io.IOException;

/**
 * Clean-room JSR-82 BluetoothStateException.
 */
public class BluetoothStateException extends IOException {
    public BluetoothStateException() {
        super();
    }

    public BluetoothStateException(String msg) {
        super(msg);
    }
}
