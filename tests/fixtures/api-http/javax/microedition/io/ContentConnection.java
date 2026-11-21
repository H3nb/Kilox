// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP 2.0 API declaration; excluded from fixture JARs.
package javax.microedition.io;

import java.io.IOException;

public interface ContentConnection extends StreamConnection {
    String getType();
    String getEncoding();
    long getLength() throws IOException;
}
