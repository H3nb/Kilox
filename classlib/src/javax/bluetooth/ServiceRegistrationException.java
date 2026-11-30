// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import java.io.IOException;

/** Clean-room JSR-82 ServiceRegistrationException. */
public class ServiceRegistrationException extends IOException {
    public ServiceRegistrationException() {
    }

    public ServiceRegistrationException(String msg) {
        super(msg);
    }
}
