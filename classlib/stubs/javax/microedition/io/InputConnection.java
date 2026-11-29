// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.io.InputConnection. */
public interface InputConnection extends Connection {
    InputStream openInputStream() throws IOException;
    DataInputStream openDataInputStream() throws IOException;
}
