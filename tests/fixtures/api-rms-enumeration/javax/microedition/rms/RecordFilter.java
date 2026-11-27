/* SPDX-License-Identifier: GPL-3.0-only */
package javax.microedition.rms;

public interface RecordFilter {
    boolean matches(byte[] candidate);
}
