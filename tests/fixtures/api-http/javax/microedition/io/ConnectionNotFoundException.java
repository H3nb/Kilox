// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only CLDC 1.1 API declaration; excluded from fixture JARs.
package javax.microedition.io;

import java.io.IOException;

public class ConnectionNotFoundException extends IOException {
    public ConnectionNotFoundException() {
    }

    public ConnectionNotFoundException(String message) {
        super(message);
    }
}
