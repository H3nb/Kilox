// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io;

import java.io.IOException;

/**
 * Clean-room MIDP 2.0 HttpsConnection interface.
 */
public interface HttpsConnection extends HttpConnection {
    SecurityInfo getSecurityInfo() throws IOException;
    int getPort();
}
