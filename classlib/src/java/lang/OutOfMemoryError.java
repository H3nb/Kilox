// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room CLDC 1.1 OutOfMemoryError. */
public class OutOfMemoryError extends VirtualMachineError {
    public OutOfMemoryError() {
        super();
    }

    public OutOfMemoryError(String s) {
        super(s);
    }
}
