// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

public interface ContentConnection extends StreamConnection {
    String getType();
    String getEncoding();
    long getLength();
}
