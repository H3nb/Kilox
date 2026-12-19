// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io;

import java.io.IOException;

public class ConnectionNotFoundException extends IOException {
    public ConnectionNotFoundException() {}
    public ConnectionNotFoundException(String s) { super(s); }
}
