// SPDX-License-Identifier: MPL-2.0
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
