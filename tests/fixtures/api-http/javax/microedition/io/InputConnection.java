// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only CLDC 1.1 API declaration; excluded from fixture JARs.
package javax.microedition.io;

import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;

public interface InputConnection extends Connection {
    InputStream openInputStream() throws IOException;
    DataInputStream openDataInputStream() throws IOException;
}
