// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io;

import java.io.IOException;

/**
 * Clean-room CLDC 1.1 StreamConnectionNotifier interface.
 */
public interface StreamConnectionNotifier extends Connection {
    StreamConnection acceptAndOpen() throws IOException;
}
