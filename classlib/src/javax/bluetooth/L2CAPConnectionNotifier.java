// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import java.io.IOException;
import javax.microedition.io.Connection;

/**
 * Clean-room JSR-82 L2CAPConnectionNotifier interface.
 */
public interface L2CAPConnectionNotifier extends Connection {
    L2CAPConnection acceptAndOpen() throws IOException;
}
