// SPDX-License-Identifier: MPL-2.0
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
