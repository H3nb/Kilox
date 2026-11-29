// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataOutputStream;
import java.io.IOException;
import java.io.OutputStream;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.io.OutputConnection. */
public interface OutputConnection extends Connection {
    OutputStream openOutputStream() throws IOException;
    DataOutputStream openDataOutputStream() throws IOException;
}
