// SPDX-License-Identifier: MPL-2.0
package javax.microedition.rms;

public interface RecordFilter {
    boolean matches(byte[] candidate);
}
